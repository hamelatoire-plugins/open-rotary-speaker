---
status: proposed
---

# A rotary speaker for bass: horn and bass rotor, crossover at 250 Hz

A rotary speaker (a Leslie-style cabinet) moves its sound around: a horn rotates above a crossover and a bass rotor below it, so the sound swings in level and pitch. Guitarists use it for organ and guitar. For bass the risk is the low end: the bass rotor and the horn's Doppler shift can smear the fundamental, and a bass guitar's body lives under 250 Hz. This records the design before any of it is built past the skeleton.

## Decisions

- **Crossover at 250 Hz by default, 120 to 800 Hz.** A real Leslie splits near 800 Hz, which would send most of a bass's fundamental and its first harmonics to the rotor. At 250 Hz everything below is the bass rotor's band; the horn takes the attack and the upper harmonics, where the swing reads as the rotary sound.
- **The lows are never delayed.** The horn's Doppler delay runs only on the high band. The low band passes through the crossover and the bass rotor's gentle amplitude swing and nothing else, so the fundamental keeps its phase and level. The test `the_bass_below_the_crossover_is_not_swung_when_the_drum_is_off` holds it to half a dB at 60 Hz.
- **Bass rotor depth defaults to 15%.** On a real Leslie the bass rotor is a strong effect. For bass it's a colour, so it starts small and is turned up by ear on a real bass.
- **Fourth-order Linkwitz-Riley crossover.** Two Butterworth biquads per side in series. Its bands sum to unit magnitude, so the crossover costs no loudness (test `the_crossover_adds_back_to_an_all_pass`).
- **Inertia: the horn spins up in about 1.2 s, the bass rotor in about 2.5 s,** each a one-pole ramp toward its target. The bass rotor turns at 0.7 of the horn's speed. Slow is 0.8 Hz (chorale), Fast 6.5 Hz (tremolo), Stop is 0.
- **Horn: amplitude and Doppler, one position per channel, opposite each other.** Level swings by up to half the horn depth; the delay swings by up to 0.8 ms (Doppler), around a 2.5 ms base.
- **Mix at 0 is the input bit for bit, and latency is zero.** Like the other pedals (ADR 0003 in Open Bass Pedalboard): nothing adds delay the host has to compensate.
- **Nothing allocates in `process`.** The delay lines are made in `Rotary::new`, which runs in `activate`.

## Options turned down

- **A 800 Hz crossover, as on a real cabinet.** It would be authentic and would move the fundamental of most bass notes to the rotor. Rejected for the low end.
- **Modelling the cabinet's mic and drum physically.** Too much for a first version. The horn and bass rotor as level and delay modulations give most of the sound.
- **Changing the crossover with a smoother.** The filters are redesigned per block when it moves (a change is heard as a small step). Smoothing it would mean two filter sets running at once; left for later if it clicks on a real bass.

## Consequences

- Hosts save the parameter ids `speed`, `horn`, `drum`, `crossover`, `mix` and `output`, and the speed enum's ids `stop`, `slow`, `fast`. Renaming one breaks every saved session, so new controls are added beside them.
- The VST3 and CLAP ids (`com.hamelatoire.rotary-speaker`, `HamelatoireRotry`) are permanent once released.
- Open questions for the next step: the editor's full layout (the skeleton only has the speed picture and sliders), a factory preset set, and listening tests on a real bass, which the tests can't do.
