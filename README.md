# Open Rotary Speaker

A rotary speaker (a Leslie-style cabinet) for bass in VST3 and CLAP formats, written in Rust with
[nice-plug](https://codeberg.org/RustAudio/nice-plug) and egui. **This is the skeleton:** the engine and
its tests build and run, the window has the basic controls, and the design is in
[`docs/adr/0001-rotary-speaker-design.md`](docs/adr/0001-rotary-speaker-design.md).

- **Speed**: Stop, Slow (0.8 Hz) or Fast (6.5 Hz). The horn and the bass rotor ramp to a new speed with
  inertia, so the change is heard as the rotor spinning up or slowing down.
- **Horn**: the highs swing in level and pitch (Doppler), the two sides of the cabinet opposite each other.
- **Bass rotor**: a gentle swing of the lows, 15% by default.
- **Crossover**: where the bass rotor hands over to the horn, 120 to 800 Hz, 250 Hz by default. The lows
  below it are never delayed.
- **Mix** and **Output**.

## Building

```sh
cargo test --lib                              # the engine and parameter tests
cargo xtask bundle rotary --release           # target/bundled/OpenRotarySpeaker.vst3 and .clap
cargo run --release --bin rotary-standalone -- --input-device ""
```

Check changes to the window in a host or the standalone, and listen on a real bass: the tests check
levels, the swing and stability, not how it sounds.

Decisions are recorded in [`docs/adr/`](docs/adr). An ADR marked `proposed` isn't built on `main` yet.

## Licence

GPL-3.0-or-later. See [COPYING](COPYING).
