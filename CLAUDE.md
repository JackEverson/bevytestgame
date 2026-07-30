# bevytestgame

A Bevy 0.19 first-person shooter, being reshaped into a reusable game template.
Design spec: `docs/superpowers/specs/2026-07-30-game-template-design.md`.

## Commands

- Build: `cargo build`
- Run: `cargo run` (must be `cargo run` — assets resolve via `CARGO_MANIFEST_DIR`)
- Fast iteration: `cargo run --features dev` (dynamic linking + asset hot-reload)
- Test: `cargo test`
- Lint gate: `cargo clippy --all-targets -- -D warnings`

## Conventions

- One module per feature, each exposing a `Plugin` that owns its own components,
  resources and systems. `main.rs` only assembles them.
- Comments explain *why*, including failures and rejected alternatives. Match
  this density — it is deliberate, not accidental.
- Data over code: weapons are `.weapon.ron` files. Levels and movement config
  are moving the same way.
- Features communicate through events, not direct calls. `combat.rs` knows
  nothing about weapons or enemies.
- Gating is by component presence (`Without<Reloading>`), not boolean flags.

## Rules

- Commit at phase boundaries only, grouping like work. Not once per change.
- Never bump Bevy, Avian or Tnua versions without being asked.
- `cargo test` must stay headless — no GPU, window or audio device.
