# Open Rotary Speaker

A rotary speaker plugin (VST3 and CLAP) in Rust, built with nice-plug and egui. The design is in
`docs/adr/0001-rotary-speaker-design.md`: read it before changing what it covers.

## Commands

```sh
cargo test --lib
cargo xtask bundle rotary --release
cargo run --release --bin rotary-standalone -- --input-device ""
```

## Where things are

- `src/rotary.rs`: the engine (the crossover, the horn's delay, the rotors' inertia), with its tests.
- `src/lib.rs`: parameters, the Plugin implementation and the audio thread's loop.
- `src/editor.rs`: the window.

## Rules

- `process` allocates nothing and never locks (`assert_process_allocs`).
- The lows below the crossover are never delayed; the bass stays solid.
- Mix 0 is a bit-exact bypass, and nothing adds latency.
- Parameter ids, enum ids and the CLAP and VST3 ids are saved by hosts: never rename them.
- A new control goes into `Settings`, the engine, `RotaryParams` and `defaults_match_the_engine_defaults`.
