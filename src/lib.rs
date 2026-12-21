use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use std::num::NonZeroU32;
use std::sync::Arc;

mod editor;
pub mod rotary;

use rotary::{Rotary, Settings, Speed, MAX_CHANNELS};

/// The rotors' speed switch: the saved ids are permanent (AGENTS.md).
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedParam {
    #[id = "stop"]
    #[name = "Stop"]
    Stop,
    #[id = "slow"]
    #[name = "Slow"]
    Slow,
    #[id = "fast"]
    #[name = "Fast"]
    Fast,
}

impl SpeedParam {
    pub fn speed(self) -> Speed {
        match self {
            Self::Stop => Speed::Stop,
            Self::Slow => Speed::Slow,
            Self::Fast => Speed::Fast,
        }
    }
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

#[derive(Params)]
pub struct RotaryParams {
    #[id = "speed"]
    pub speed: EnumParam<SpeedParam>,
    /// How far the horn swings in level and pitch.
    #[id = "horn"]
    pub horn: FloatParam,
    /// How far the bass rotor swings the lows. Small by default, to keep the bass solid.
    #[id = "drum"]
    pub drum: FloatParam,
    /// Where the bass rotor hands over to the horn, in Hz.
    #[id = "crossover"]
    pub crossover: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for RotaryParams {
    fn default() -> Self {
        let defaults = Settings::default();
        Self {
            speed: EnumParam::new("Speed", SpeedParam::Slow),
            horn: percent("Horn", defaults.horn_depth),
            drum: percent("Bass rotor", defaults.drum_depth),
            crossover: FloatParam::new(
                "Crossover",
                defaults.crossover_hz,
                FloatRange::Skewed {
                    min: rotary::MIN_CROSSOVER_HZ,
                    max: rotary::MAX_CROSSOVER_HZ,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_unit(" Hz")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),
            mix: percent("Mix", defaults.mix),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -24.0, max: 12.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
        }
    }
}

impl RotaryParams {
    /// What the engine runs with this block.
    pub fn settings(&self) -> Settings {
        Settings {
            speed: self.speed.value().speed(),
            horn_depth: self.horn.value(),
            drum_depth: self.drum.value(),
            crossover_hz: self.crossover.value(),
            mix: self.mix.value(),
            output_gain: util::db_to_gain(self.output.value()),
        }
    }
}

/// What the audio thread hands to the editor.
pub struct Shared {
    pub horn_hz: AtomicF32,
    pub horn_phase: AtomicF32,
}

impl Default for Shared {
    fn default() -> Self {
        Self { horn_hz: AtomicF32::new(0.0), horn_phase: AtomicF32::new(0.0) }
    }
}

pub struct OpenRotarySpeaker {
    params: Arc<RotaryParams>,
    editor_state: Arc<EguiEditorState>,
    shared: Arc<Shared>,
    /// Created in `activate()`, once the sample rate is known.
    engine: Option<Rotary>,
}

impl Default for OpenRotarySpeaker {
    fn default() -> Self {
        Self {
            params: Arc::new(RotaryParams::default()),
            editor_state: editor::default_state(),
            shared: Arc::new(Shared::default()),
            engine: None,
        }
    }
}

const fn layout(channels: u32) -> AudioIOLayout {
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(channels),
        main_output_channels: NonZeroU32::new(channels),
        names: PortNames { layout: None, main_input: Some("Input"), main_output: Some("Output"), aux_inputs: &[], aux_outputs: &[] },
        ..AudioIOLayout::const_default()
    }
}

impl Plugin for OpenRotarySpeaker {
    const NAME: &'static str = "Open Rotary Speaker";
    const VENDOR: &'static str = "hamelatoire";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[layout(2), layout(1)];

    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = editor::Editor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.editor_state.clone(), self.params.clone(), self.shared.clone())
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        // The crossover and the horn's delay are all-pass or causal, so nothing is delayed.
        context.set_latency_samples(0);
        self.engine = Some(Rotary::new(buffer_config.sample_rate));
        true
    }

    fn reset(&mut self) {
        if let Some(engine) = self.engine.as_mut() {
            engine.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(engine) = self.engine.as_mut() else {
            return ProcessStatus::Normal;
        };
        let params = &*self.params;

        let mut input = [0.0; MAX_CHANNELS];
        let mut output = [0.0; MAX_CHANNELS];
        for mut samples in buffer.iter_samples() {
            let settings = params.settings();
            let channels = samples.len().min(MAX_CHANNELS);
            for c in 0..channels {
                input[c] = samples.get_mut(c).copied().unwrap_or(0.0);
            }
            engine.process(&settings, &input[..channels], &mut output[..channels]);
            for c in 0..channels {
                if let Some(sample) = samples.get_mut(c) {
                    *sample = output[c];
                }
            }
        }

        self.shared.horn_hz.store(engine.horn_hz(), std::sync::atomic::Ordering::Relaxed);
        self.shared.horn_phase.store(engine.horn_phase(), std::sync::atomic::Ordering::Relaxed);
        ProcessStatus::Normal
    }
}

impl ClapPlugin for OpenRotarySpeaker {
    const CLAP_ID: &'static str = "com.hamelatoire.rotary-speaker";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("A rotary speaker with a horn and a bass rotor, with the low end kept solid");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::Utility];
}

impl Vst3Plugin for OpenRotarySpeaker {
    const VST3_CLASS_ID: [u8; 16] = *b"HamelatoireRotry";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Modulation];
}

nice_export_clap!(OpenRotarySpeaker);
nice_export_vst3!(OpenRotarySpeaker);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_engine_defaults() {
        let params = RotaryParams::default();
        let engine = Settings::default();
        assert_eq!(params.settings(), engine);
    }

    #[test]
    fn the_bass_rotor_starts_small() {
        assert!(Settings::default().drum_depth <= 0.2);
        assert!(Settings::default().crossover_hz <= 300.0);
    }
}
