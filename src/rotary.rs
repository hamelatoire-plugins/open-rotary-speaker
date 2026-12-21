//! The rotary speaker's engine: a Leslie-style cabinet with a horn and a bass rotor (ADR 0001).
//!
//! The input is split at a crossover (a fourth-order Linkwitz-Riley, two Butterworth biquads in
//! series per side). The highs go to the horn: a rotating pair of positions that makes an
//! amplitude swing and a Doppler shift, one position per channel and the two opposite. The lows
//! go to the bass rotor: a slower, gentler amplitude swing. Below the crossover the low end is
//! never delayed or filtered beyond the crossover itself, so the bass stays solid (ADR 0001).
//!
//! Nothing here allocates after `Rotary::new`, so it is safe to call from `process`.

use std::f32::consts::{PI, TAU};

/// The most channels the engine handles: a stereo pair, or one mono channel.
pub const MAX_CHANNELS: usize = 2;

/// The horn's delay line is this long, in milliseconds. The Doppler delay stays inside it.
pub const DELAY_BUFFER_MS: f32 = 10.0;
/// The horn's delay at the middle of its swing, in milliseconds.
pub const HORN_BASE_DELAY_MS: f32 = 2.5;
/// How far the horn's delay swings either side of the base, at full depth, in milliseconds.
pub const HORN_DOPPLER_MS: f32 = 0.8;

/// The horn's speed when it's slow ("chorale") and fast ("tremolo"), in turns per second.
pub const HORN_SLOW_HZ: f32 = 0.8;
pub const HORN_FAST_HZ: f32 = 6.5;
/// The bass rotor turns at this fraction of the horn's speed.
pub const DRUM_RATIO: f32 = 0.7;
/// How long each rotor takes to reach a new speed, in seconds (its inertia). The horn is light
/// and gets up to speed quickly; the bass rotor is heavy and takes longer.
pub const HORN_INERTIA_S: f32 = 1.2;
pub const DRUM_INERTIA_S: f32 = 2.5;

pub const MIN_CROSSOVER_HZ: f32 = 120.0;
pub const MAX_CROSSOVER_HZ: f32 = 800.0;

/// The rotors' speed setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    Stop,
    Slow,
    Fast,
}

impl Speed {
    /// The horn's target speed in turns per second. The rotors ramp to it.
    pub fn horn_target_hz(self) -> f32 {
        match self {
            Self::Stop => 0.0,
            Self::Slow => HORN_SLOW_HZ,
            Self::Fast => HORN_FAST_HZ,
        }
    }
}

/// What the editor and the host set, read once per block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub speed: Speed,
    /// The horn's amplitude swing and Doppler depth, 0 to 1.
    pub horn_depth: f32,
    /// The bass rotor's amplitude swing, 0 to 1. Kept small by default for the low end.
    pub drum_depth: f32,
    /// The crossover between the bass rotor and the horn, in Hz.
    pub crossover_hz: f32,
    /// The wet level, 0 to 1. At 0 the output is the input, bit for bit.
    pub mix: f32,
    /// The output gain, linear.
    pub output_gain: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            speed: Speed::Slow,
            horn_depth: 0.6,
            drum_depth: 0.15,
            crossover_hz: 250.0,
            mix: 1.0,
            output_gain: 1.0,
        }
    }
}

/// A second-order biquad (RBJ cookbook), in direct form II transposed.
#[derive(Debug, Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    /// A Butterworth low-pass or high-pass at `fc` Hz (Q = 1/sqrt(2)).
    fn butterworth(sample_rate: f32, fc: f32, highpass: bool) -> Self {
        let q = std::f32::consts::FRAC_1_SQRT_2;
        let w0 = TAU * fc / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = if highpass {
            ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0)
        } else {
            ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0)
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// A fourth-order Linkwitz-Riley crossover: two Butterworth biquads in series each way, so the
/// two bands add back up to an all-pass rather than leaving a hole at the crossover.
#[derive(Debug, Clone, Copy, Default)]
struct Crossover {
    low: [Biquad; 2],
    high: [Biquad; 2],
}

impl Crossover {
    fn set(&mut self, sample_rate: f32, fc: f32) {
        self.low = [Biquad::butterworth(sample_rate, fc, false); 2];
        self.high = [Biquad::butterworth(sample_rate, fc, true); 2];
    }

    fn reset(&mut self) {
        for b in self.low.iter_mut().chain(self.high.iter_mut()) {
            b.reset();
        }
    }

    /// The low and high bands of one sample.
    fn split(&mut self, x: f32) -> (f32, f32) {
        let mut low = x;
        for b in &mut self.low {
            low = b.process(low);
        }
        let mut high = x;
        for b in &mut self.high {
            high = b.process(high);
        }
        (low, high)
    }
}

/// A circular buffer the horn's Doppler reads from at a fractional delay.
#[derive(Debug, Clone, Default)]
struct DelayLine {
    buf: Vec<f32>,
    write: usize,
}

impl DelayLine {
    fn with_capacity(samples: usize) -> Self {
        Self { buf: vec![0.0; samples.max(4)], write: 0 }
    }

    /// Writes one sample; the next `read` is relative to it.
    fn push(&mut self, x: f32) {
        let n = self.buf.len();
        self.buf[self.write] = x;
        self.write = (self.write + 1) % n;
    }

    /// The sample `delay` samples before the last one pushed, linearly interpolated.
    fn read(&self, delay: f32) -> f32 {
        let n = self.buf.len() as f32;
        let max = n - 2.0;
        let d = delay.clamp(1.0, max);
        let pos = (self.write as f32 - 1.0 - d).rem_euclid(n);
        let i0 = pos.floor() as usize % self.buf.len();
        let i1 = (i0 + 1) % self.buf.len();
        let frac = pos - pos.floor();
        self.buf[i0] + (self.buf[i1] - self.buf[i0]) * frac
    }

    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|s| *s = 0.0);
        self.write = 0;
    }
}

/// The rotary speaker engine. Create it in `activate`, once the sample rate is known.
pub struct Rotary {
    sample_rate: f32,
    crossover: [Crossover; MAX_CHANNELS],
    horn_delay: [DelayLine; MAX_CHANNELS],
    /// The horn's and the bass rotor's current speeds, in turns per second. They ramp toward
    /// their targets, so a change of speed is heard as the rotor spinning up or slowing down.
    horn_hz: f32,
    drum_hz: f32,
    /// Where each rotor is in its turn, 0 to 1.
    horn_phase: f32,
    drum_phase: f32,
    /// The crossover the filters were last set for, so they're only redesigned when it moves.
    crossover_hz: f32,
}

impl Rotary {
    pub fn new(sample_rate: f32) -> Self {
        let sample_rate = sample_rate.max(1.0);
        let capacity = (DELAY_BUFFER_MS * 0.001 * sample_rate).ceil() as usize + 4;
        let mut engine = Self {
            sample_rate,
            crossover: [Crossover::default(); MAX_CHANNELS],
            horn_delay: std::array::from_fn(|_| DelayLine::with_capacity(capacity)),
            horn_hz: 0.0,
            drum_hz: 0.0,
            horn_phase: 0.0,
            drum_phase: 0.0,
            crossover_hz: 0.0,
        };
        engine.set_crossover(Settings::default().crossover_hz);
        engine
    }

    /// Clears the filters, the delay lines and the rotors' phases. The speeds are kept, so a
    /// reset doesn't make the rotors spin up again.
    pub fn reset(&mut self) {
        for c in &mut self.crossover {
            c.reset();
        }
        for d in &mut self.horn_delay {
            d.clear();
        }
        self.horn_phase = 0.0;
        self.drum_phase = 0.0;
    }

    fn set_crossover(&mut self, fc: f32) {
        let fc = fc.clamp(MIN_CROSSOVER_HZ, MAX_CROSSOVER_HZ);
        if (fc - self.crossover_hz).abs() < f32::EPSILON {
            return;
        }
        self.crossover_hz = fc;
        for c in &mut self.crossover {
            c.set(self.sample_rate, fc);
        }
    }

    /// Processes one frame. `input` and `output` hold one sample per channel, up to
    /// `MAX_CHANNELS`. Both are read and written in place of the host's buffer.
    pub fn process(&mut self, settings: &Settings, input: &[f32], output: &mut [f32]) {
        self.set_crossover(settings.crossover_hz);

        // Each rotor's speed moves a fraction of the way to its target every sample: a one-pole
        // whose time constant is the rotor's inertia.
        let horn_target = settings.speed.horn_target_hz();
        let drum_target = horn_target * DRUM_RATIO;
        let horn_k = 1.0 - (-1.0 / (HORN_INERTIA_S * self.sample_rate)).exp();
        let drum_k = 1.0 - (-1.0 / (DRUM_INERTIA_S * self.sample_rate)).exp();
        self.horn_hz += (horn_target - self.horn_hz) * horn_k;
        self.drum_hz += (drum_target - self.drum_hz) * drum_k;
        self.horn_phase = (self.horn_phase + self.horn_hz / self.sample_rate).fract();
        self.drum_phase = (self.drum_phase + self.drum_hz / self.sample_rate).fract();

        let channels = input.len().min(output.len()).min(MAX_CHANNELS);
        for c in 0..channels {
            let x = input[c];
            let dry = x;
            let (low, high) = self.crossover[c].split(x);

            // The two positions face each other: the right channel's angle is half a turn on.
            let angle = TAU * (self.horn_phase + 0.5 * c as f32);
            let horn_gain = 1.0 + 0.5 * settings.horn_depth * angle.cos();
            let delay_ms = HORN_BASE_DELAY_MS + HORN_DOPPLER_MS * settings.horn_depth * angle.sin();
            self.horn_delay[c].push(high);
            let horn = self.horn_delay[c].read(delay_ms * 0.001 * self.sample_rate) * horn_gain;

            // The bass rotor only swings the bass gently, and the crossover has already split it
            // off from the horn, so the lows never pass through the horn's delay.
            let drum_angle = TAU * (self.drum_phase + 0.5 * c as f32);
            let bass = low * (1.0 + 0.5 * settings.drum_depth * drum_angle.cos());

            let wet = bass + horn;
            // At mix 0 this is `dry * 1.0 + 0.0`, the input bit for bit.
            let mixed = dry * (1.0 - settings.mix) + wet * settings.mix;
            output[c] = mixed * settings.output_gain;
        }
    }

    /// The horn's current speed in turns per second, for the editor.
    pub fn horn_hz(&self) -> f32 {
        self.horn_hz
    }

    /// The bass rotor's current speed in turns per second, for the editor.
    pub fn drum_hz(&self) -> f32 {
        self.drum_hz
    }

    /// The horn's phase, 0 to 1, for the editor's picture of the rotor.
    pub fn horn_phase(&self) -> f32 {
        self.horn_phase
    }
}

/// The sound level of a sine: its RMS over `n` samples, for the tests.
#[cfg(test)]
fn sine(freq: f32, sample_rate: f32, n: usize, amplitude: f32) -> Vec<f32> {
    (0..n).map(|i| amplitude * (TAU * freq * i as f32 / sample_rate).sin()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn run(engine: &mut Rotary, settings: &Settings, input: &[f32]) -> Vec<[f32; 2]> {
        let mut out = Vec::with_capacity(input.len());
        for &x in input {
            let mut o = [0.0; 2];
            engine.process(settings, &[x, x], &mut o);
            out.push(o);
        }
        out
    }

    fn rms(samples: impl Iterator<Item = f32>) -> f32 {
        let (sum, n) = samples.fold((0.0f64, 0usize), |(s, n), x| (s + (x * x) as f64, n + 1));
        (sum / n.max(1) as f64).sqrt() as f32
    }

    #[test]
    fn mix_zero_is_a_bit_exact_bypass() {
        let mut engine = Rotary::new(SR);
        let settings = Settings { mix: 0.0, speed: Speed::Fast, horn_depth: 1.0, drum_depth: 1.0, ..Settings::default() };
        let input = sine(1_234.0, SR, 4_096, 0.7);
        for (frame, &x) in run(&mut engine, &settings, &input).iter().zip(&input) {
            assert_eq!(frame[0], x);
            assert_eq!(frame[1], x);
        }
    }

    #[test]
    fn the_bass_below_the_crossover_is_not_swung_when_the_drum_is_off() {
        // With the bass rotor off, the lows only go through the crossover's low band, which is
        // flat to within a fraction of a dB at 60 Hz for a 250 Hz crossover.
        let mut engine = Rotary::new(SR);
        let settings = Settings { drum_depth: 0.0, horn_depth: 1.0, speed: Speed::Fast, ..Settings::default() };
        let input = sine(60.0, SR, 48_000, 0.5);
        let out = run(&mut engine, &settings, &input);
        let settled = 24_000..48_000;
        let level_in = rms(input[settled.clone()].iter().copied());
        let level_out = rms(out[settled].iter().map(|f| f[0]));
        let change_db = 20.0 * (level_out / level_in).log10();
        assert!(change_db.abs() < 0.5, "60 Hz changed by {change_db} dB");
    }

    #[test]
    fn the_horn_swings_the_highs_between_the_channels() {
        // A 2 kHz tone through a fast horn: the left channel's level over 50 ms windows swings
        // by more than a third, as the horn turns past its microphone.
        let mut engine = Rotary::new(SR);
        let settings = Settings { speed: Speed::Fast, horn_depth: 1.0, drum_depth: 0.0, ..Settings::default() };
        let input = sine(2_000.0, SR, 6 * 48_000, 0.5);
        let out = run(&mut engine, &settings, &input);
        let window = 2_400; // 50 ms
        let levels: Vec<f32> = out[2 * 48_000..]
            .chunks(window)
            .map(|c| rms(c.iter().map(|f| f[0])))
            .collect();
        let max = levels.iter().cloned().fold(0.0f32, f32::max);
        let min = levels.iter().cloned().fold(f32::MAX, f32::min);
        assert!(max / min > 1.33, "the horn's swing was only {}", max / min);
    }

    #[test]
    fn stopped_horn_is_steady() {
        let mut engine = Rotary::new(SR);
        let settings = Settings { speed: Speed::Stop, horn_depth: 1.0, drum_depth: 0.0, ..Settings::default() };
        // Let the speed ramp down from its start (zero) and the delay settle.
        let input = sine(2_000.0, SR, 3 * 48_000, 0.5);
        let out = run(&mut engine, &settings, &input);
        assert!(engine.horn_hz() < 1e-3, "stopped horn still turns at {} Hz", engine.horn_hz());
        let tail: Vec<f32> = out[2 * 48_000..].chunks(2_400).map(|c| rms(c.iter().map(|f| f[0]))).collect();
        let max = tail.iter().cloned().fold(0.0f32, f32::max);
        let min = tail.iter().cloned().fold(f32::MAX, f32::min);
        assert!(max / min < 1.05, "a stopped horn still swings: {}", max / min);
    }

    #[test]
    fn the_rotors_spin_up_and_slow_down_with_inertia() {
        let mut engine = Rotary::new(SR);
        let fast = Settings { speed: Speed::Fast, ..Settings::default() };
        let silence = vec![0.0; 12 * 48_000];
        // Twelve seconds is ten time constants of the bass rotor, so both have arrived.
        run(&mut engine, &fast, &silence);
        assert!(engine.horn_hz() > 0.98 * HORN_FAST_HZ, "the horn only reached {} Hz", engine.horn_hz());
        assert!(engine.drum_hz() > 0.98 * HORN_FAST_HZ * DRUM_RATIO, "the bass rotor only reached {} Hz", engine.drum_hz());

        // One second after stopping the horn has only lost a little of its speed.
        let stop = Settings { speed: Speed::Stop, ..Settings::default() };
        run(&mut engine, &stop, &silence[..48_000]);
        assert!(engine.horn_hz() > 0.3 * HORN_FAST_HZ, "the horn stopped too quickly");
        run(&mut engine, &stop, &silence[..11 * 48_000]);
        assert!(engine.horn_hz() < 0.01, "the horn didn't stop");
    }

    #[test]
    fn nan_free_at_the_extremes() {
        let mut engine = Rotary::new(SR);
        for speed in [Speed::Stop, Speed::Slow, Speed::Fast] {
            for crossover_hz in [MIN_CROSSOVER_HZ, MAX_CROSSOVER_HZ] {
                let settings = Settings {
                    speed,
                    horn_depth: 1.0,
                    drum_depth: 1.0,
                    crossover_hz,
                    mix: 1.0,
                    output_gain: 4.0,
                };
                // A deterministic noise-like input at full scale.
                let mut seed = 0x1234_5678u32;
                for _ in 0..24_000 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let x = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
                    let mut o = [0.0; 2];
                    engine.process(&settings, &[x, -x], &mut o);
                    assert!(o[0].is_finite() && o[1].is_finite());
                    assert!(o[0].abs() < 100.0 && o[1].abs() < 100.0);
                }
            }
        }
    }

    #[test]
    fn the_delay_line_reads_back_what_was_pushed() {
        let mut line = DelayLine::with_capacity(16);
        for i in 0..10 {
            line.push(i as f32);
        }
        // Three samples back from the last one (9) is 6.
        assert!((line.read(3.0) - 6.0).abs() < 1e-5);
        // Half way between 6 and 7.
        assert!((line.read(2.5) - 6.5).abs() < 1e-5);
    }

    #[test]
    fn the_crossover_adds_back_to_an_all_pass() {
        // The Linkwitz-Riley bands sum to unit magnitude: a sine through both bands keeps its
        // level once they're added, so the crossover itself costs nothing in loudness.
        let mut x = Crossover::default();
        x.set(SR, 250.0);
        let input = sine(1_000.0, SR, 48_000, 0.5);
        let out: Vec<f32> = input.iter().map(|&s| {
            let (lo, hi) = x.split(s);
            lo + hi
        }).collect();
        let change_db = 20.0 * (rms(out[24_000..].iter().copied()) / rms(input[24_000..].iter().copied())).log10();
        assert!(change_db.abs() < 0.5, "the crossover changes the level by {change_db} dB");
    }
}
