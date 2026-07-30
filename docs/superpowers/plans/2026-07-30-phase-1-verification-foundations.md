# Game Template — Phased Roadmap and Phase 1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Establish the verification loop — tests, lint gate, diagnostics — and clear the known correctness bugs, so every later phase can be checked automatically rather than by watching a screen.

**Architecture:** No structural change in this phase. The crate stays as-is. This phase exists to make the *next* five phases verifiable, which is the prerequisite for agent-driven work.

**Tech Stack:** Rust 2024, Bevy 0.19, Avian 3D 0.7, bevy-tnua 0.32, RON, `rand` 0.9.

## Global Constraints

- Bevy 0.19, Avian 0.7, bevy-tnua 0.32, edition 2024. Do not bump versions.
- `cargo clippy --all-targets -- -D warnings` must pass at the end of every phase.
- `cargo test` must run headless — no GPU, no window, no audio device.
- **Commit at phase boundaries only.** Group like work into one commit per phase. Do not commit per task.
- Comments explain *why*, not *what*. Match the density and voice of the existing code, which is unusually well commented — this is a deliberate house style.
- This project exists to learn ECS. Where two approaches are close, take the one that teaches a concept and name the concept in a comment.

---

## Phased Roadmap

Six phases. Each leaves the game working and committable. Later phases get their own plan document, written when the phase starts — writing bite-sized steps for Phase 6 now would mean inventing perf numbers that do not exist yet.

| Phase | Contents | Why here |
|---|---|---|
| **1 (this plan)** | Lint gate, test harness, diagnostics, correctness fixes, `CLAUDE.md` | Agent-driven work needs gates before it needs changes |
| **2** | Workspace split into `game_core` + `game` | Mechanical file moves; cheapest while the codebase is small |
| **3** | `GameState`, main menu, pause, settings persistence | Touches every plugin's registration; must precede content work |
| **4** | Data-driven content: `.controls.ron`, `EnemyRegistry`, `DeathBehaviour`, level `.ron` | Needs the crate boundary from Phase 2 to be meaningful |
| **5** | Balance and scale: 5× ranges, 3× geometry, contact damage, wave counts | Needs levels as data from Phase 4 to be editable |
| **6** | Horde perf to 110 enemies, measurement-gated | Needs diagnostics from Phase 1 and wave data from Phase 5 |

**Why the split (Phase 2) precedes the menu (Phase 3):** the menu adds several hundred lines that would otherwise have to be moved across crates afterwards.

**Why the menu precedes content:** every spawn moves from `Startup` to `OnEnter(GameState::Playing)`. Doing content first means redoing it.

---

## File Structure — Phase 1

| File | Responsibility |
|---|---|
| `CLAUDE.md` (create) | Commands, conventions, architecture rules for future sessions |
| `src/diagnostics.rs` (create) | FPS overlay behind a toggle; the measurement tool for Phase 6 |
| `src/test_support.rs` (create) | Headless `App` builder shared by all integration tests |
| `src/enemy.rs` (modify) | Stagger fix; `Static` → `Kinematic` |
| `src/weapons/firing.rs` (modify) | Shared impact assets; clippy type alias |
| `src/weapons/mod.rs` (modify) | `ApplyDeferred` between melee and firing |
| `src/pickup.rs` (modify) | Clippy redundant-closure fix |
| `src/encounter.rs` (modify) | Clippy derivable-impl and doc-indent fixes |
| `src/animation.rs` (modify) | Clippy type-complexity alias |
| `src/main.rs` (modify) | Register `DiagnosticsPlugin`, declare new modules |

---

## Task 1: Clear clippy and add CLAUDE.md

Eight warnings today, all cosmetic. Clearing them lets `-D warnings` become a gate, which is what stops later phases silently accumulating lint debt.

**Files:**
- Create: `CLAUDE.md`
- Modify: `src/pickup.rs:119`, `src/encounter.rs:148`, `src/encounter.rs:152-159`, `src/animation.rs:133`, `src/enemy.rs:411`, `src/weapons/firing.rs:33`, `src/weapons/melee.rs:47`

**Interfaces:**
- Consumes: nothing.
- Produces: a clean `cargo clippy --all-targets -- -D warnings`. No API surface.

- [ ] **Step 1: See the current warnings**

Run: `cargo clippy --all-targets --message-format=short 2>&1 | grep warning`

Expected: 8 warnings across the files listed above.

- [ ] **Step 2: Apply the two auto-fixable ones**

Run: `cargo clippy --fix --bin bevytestgame --allow-dirty`

This fixes `pickup.rs:119` (redundant closure `|pouch| choose_kind(pouch)` → `choose_kind`) and the `encounter.rs` doc-list indentation.

- [ ] **Step 3: Replace the hand-written Default in encounter.rs**

`WaveProgress` has a manual `Default` impl that clippy flags as derivable. `current: 0` and `countdown: None` are both the derived defaults, so:

```rust
#[derive(Resource, Default)]
struct WaveProgress {
    current: usize,
    /// Counts down after a wave clears. `None` while one is still being fought
    /// - an `Option` rather than a bool plus a timer, so the two cannot
    /// disagree with each other.
    countdown: Option<Timer>,
}
```

Delete the `impl Default for WaveProgress` block entirely.

- [ ] **Step 4: Add type aliases for the four complex-query warnings**

Each is a query type long enough that clippy objects. Add an alias directly above the system that uses it. In `src/enemy.rs`, above `cull_fallen`:

```rust
/// Anything that should be removed when it leaves the world: live enemies and
/// the corpses and ragdoll parts they leave behind.
type FallenQuery<'w, 's> = Query<'w, 's, (Entity, &'static GlobalTransform), Or<(With<Enemy>, With<Corpse>)>>;
```

and change the signature to `fallen: FallenQuery`.

Apply the same treatment in `animation.rs:133` (`characters`), `weapons/firing.rs:33` (`players`), and `weapons/melee.rs:47` (`players`). Name each alias after what it selects, not after its shape.

- [ ] **Step 5: Verify the gate passes**

Run: `cargo clippy --all-targets -- -D warnings`

Expected: exits 0, no output beyond `Finished`.

- [ ] **Step 6: Write CLAUDE.md**

```markdown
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
```

- [ ] **Step 7: Confirm the build still runs**

Run: `cargo run` — let it open, then close the window.

Expected: window opens, no new errors in stdout beyond the known `Unknown vertex attribute COLOR_1`.

**Do not commit. Phase 1 commits once, at the end.**

---

## Task 2: Headless test harness

Every later phase depends on being able to assert against a running world without a GPU. This builds that once.

**Files:**
- Create: `src/test_support.rs`
- Modify: `src/main.rs` (declare the module)

**Interfaces:**
- Consumes: nothing.
- Produces: `test_support::test_app() -> App` — an `App` with `MinimalPlugins` (task pool, frame count, time) and no rendering, windowing or audio. `test_support::advance(&mut App, secs: f32)` — advances the clock by a fixed step and runs one update, so timer-driven systems are testable deterministically.

- [ ] **Step 1: Write the module**

```rust
//! Shared setup for headless tests.
//!
//! Tests must run without a GPU, window or audio device, so they use
//! `MinimalPlugins` rather than `DefaultPlugins`. That gives a task pool, a
//! frame counter and a `Time` resource - enough for any system that is not
//! actually drawing something.
//!
//! Time is advanced explicitly rather than left to the wall clock. A test that
//! depends on how long it happened to take is a test that fails on a slow
//! machine.

#![cfg(test)]

use bevy::prelude::*;
use std::time::Duration;

/// An `App` with the minimum needed to run systems and observers.
///
/// `MinimalPlugins` rather than `DefaultPlugins`: a task pool, a frame counter
/// and a clock, with no renderer, window or audio device to require a GPU.
pub fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);

    // Virtual time clamps a single frame to `max_delta` - 250ms by default - so
    // that one stalled frame cannot make the simulation leap. Tests deliberately
    // jump whole seconds at a time (a 2.2s reload, a 60s corpse lifetime), and
    // with the clamp in place those advances would silently arrive short and the
    // test would fail for a reason that has nothing to do with what it asserts.
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(Duration::from_secs(3600));

    // Warm-up frame. `Time<Real>` derives its delta from the gap since the
    // previous update, so the very first update has no previous instant to
    // measure against and reports zero however the clock is driven. Burning
    // that frame here - with an explicit zero step, so it contributes nothing
    // to `elapsed` - means the first `advance` a test calls is the first one
    // that counts. Without it every test silently loses its opening step.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    app.update();

    app
}

/// Advances the clock by `secs` and runs exactly one update.
///
/// `TimeUpdateStrategy::ManualDuration` is the hook Bevy provides for this:
/// `time_system` runs in `First` on every update and would otherwise overwrite
/// `Time` from the real clock, so setting the delta directly on `Time` before
/// calling `update` does not survive the frame it was set for. Driving the
/// strategy instead means the delta a system reads is exactly this value, and
/// a test cannot fail because the machine running it was busy.
pub fn advance(app: &mut App, secs: f32) {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        Duration::from_secs_f32(secs),
    ));
    app.update();
}
```

- [ ] **Step 2: Declare the module in main.rs**

Add alongside the other `mod` declarations:

```rust
#[cfg(test)]
mod test_support;
```

- [ ] **Step 3: Write a test proving the harness works**

Add at the bottom of `src/test_support.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Ticks(u32);

    fn count(mut ticks: ResMut<Ticks>) {
        ticks.0 += 1;
    }

    #[test]
    fn advance_runs_exactly_one_update() {
        let mut app = test_app();
        app.init_resource::<Ticks>().add_systems(Update, count);

        advance(&mut app, 0.1);
        advance(&mut app, 0.1);

        assert_eq!(app.world().resource::<Ticks>().0, 2);
    }

    #[test]
    fn advance_sets_the_delta_exactly() {
        let mut app = test_app();
        advance(&mut app, 0.25);

        assert_eq!(app.world().resource::<Time>().delta_secs(), 0.25);
    }
}
```

- [ ] **Step 4: Run them**

Run: `cargo test test_support`

Expected: 2 passed.

---

## Task 3: Characterisation tests for pure logic

These functions already work. The tests lock in current behaviour so Phase 5's retuning cannot silently change it. This is characterisation testing, not TDD — the tests pass on first run, and that is the correct outcome here.

**Files:**
- Modify: `src/weapons/mod.rs` (test module for `AmmoPouch`)
- Modify: `src/weapons/asset.rs` (test module for `model_rotation`)
- Modify: `src/weapons/melee.rs` (test module for `swing_pose`)

**Interfaces:**
- Consumes: `AmmoPouch::{get, add, take}`, `Weapon::model_rotation`, `melee::swing_pose`.
- Produces: no new API. `swing_pose` must change from private to `pub(crate)` if it is not already reachable from its own test module — it is in the same file, so no change is needed.

- [ ] **Step 1: Test AmmoPouch partial draws**

Add to the bottom of `src/weapons/mod.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_returns_what_was_available_not_what_was_asked() {
        let mut pouch = AmmoPouch::default();
        pouch.add(AmmoKind::Shells, 4);

        // The partial-reload case: asked for a full magazine, only four left.
        assert_eq!(pouch.take(AmmoKind::Shells, 6), 4);
        assert_eq!(pouch.get(AmmoKind::Shells), 0);
    }

    #[test]
    fn take_from_an_unheld_kind_yields_nothing() {
        let mut pouch = AmmoPouch::default();
        assert_eq!(pouch.take(AmmoKind::Cells, 10), 0);
    }

    #[test]
    fn kinds_pool_separately() {
        let mut pouch = AmmoPouch::default();
        pouch.add(AmmoKind::Shells, 10);
        pouch.add(AmmoKind::Cells, 20);

        pouch.take(AmmoKind::Shells, 10);

        assert_eq!(pouch.get(AmmoKind::Shells), 0);
        assert_eq!(pouch.get(AmmoKind::Cells), 20);
    }
}
```

- [ ] **Step 2: Test the degrees-to-radians conversion**

Add to the bottom of `src/weapons/asset.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn weapon_rotated(degrees: [f32; 3]) -> Quat {
        Weapon {
            name: "test".into(),
            model: String::new(),
            sound: String::new(),
            crosshair: String::new(),
            model_offset: [0.0; 3],
            model_rotation: degrees,
            model_scale: 1.0,
            ammo: AmmoKind::Shells,
            magazine_size: 1,
            starting_reserve: 0,
            reload_time: 0.0,
            cooldown: 0.0,
            max_distance: 1.0,
            damage: 0.0,
            spread: 0.0,
            shot_count: 1,
            kick_min: [0.0; 2],
            kick_max: [0.0; 2],
        }
        .model_rotation()
    }

    #[test]
    fn the_180_degree_turn_in_the_weapon_files_is_a_half_turn() {
        // Both shipped weapons carry `model_rotation: (0, 180, 0)` because the
        // models are authored facing +Z. If this stopped being a half turn the
        // guns would point backwards.
        let rotated = weapon_rotated([0.0, 180.0, 0.0]) * Vec3::Z;
        assert!((rotated - Vec3::NEG_Z).length() < 1e-5, "got {rotated:?}");
    }

    #[test]
    fn zero_degrees_is_identity() {
        assert!(weapon_rotated([0.0; 3]).is_near_identity());
    }
}
```

- [ ] **Step 3: Test the melee swing phases**

Add to the bottom of `src/weapons/melee.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_swing_starts_and_ends_at_rest() {
        let (start, start_rotation) = swing_pose(0.0);
        assert_eq!(start, Vec3::ZERO);
        assert!(start_rotation.is_near_identity());

        // At the very end of the swing the weapon must be back where sway
        // expects to find it, or the next frame snaps.
        let (end, end_rotation) = swing_pose(SWING_TIME);
        assert!(end.length() < 1e-4, "got {end:?}");
        assert!(end_rotation.is_near_identity());
    }

    #[test]
    fn the_weapon_is_fully_wound_up_when_damage_lands() {
        // Contact and the end of the windup are the same instant by design:
        // what you see and what the game does are one event, not two.
        let (translation, _) = swing_pose(CONTACT_TIME);
        assert!((translation - WINDUP_OFFSET).length() < 1e-4);
    }

    #[test]
    fn the_sweep_carries_the_weapon_left() {
        // Windup is to the right (+x), follow-through to the left (-x).
        let (windup, _) = swing_pose(CONTACT_TIME);
        let (follow, _) = swing_pose(CONTACT_TIME + SWEEP_TIME);
        assert!(windup.x > 0.0, "windup should be right of centre");
        assert!(follow.x < 0.0, "follow-through should be left of centre");
    }
}
```

- [ ] **Step 4: Run the lot**

Run: `cargo test`

Expected: 10 passed (2 from Task 2, 8 here). All pass on first run — these describe existing correct behaviour.

---

## Task 4: Fix the hoverer stagger (TDD)

This one is a real bug, so it gets real TDD: the test fails first.

The intent was that hoverers not fire in lockstep. The implementation varies the interval by `(position.x.abs() % 1.0) * 0.5`, and every hoverer in `WAVES` is authored at a whole-numbered x, so the offset is `0.0` for all of them.

The fix also corrects the *approach*. Varying the interval makes some hoverers permanently slower and lets them drift back into sync. Varying the starting **phase** while keeping the interval identical is what "staggered" should mean.

**Files:**
- Modify: `src/enemy.rs` — the `Hoverer` spawn arm and the `Hoverer` struct's construction

**Interfaces:**
- Consumes: `spawn_enemy(commands, assets, kind, position) -> Entity` (unchanged signature).
- Produces: `enemy::stagger_phase(rng: &mut impl Rng, interval: f32) -> Duration` — a pure helper returning a starting elapsed time uniformly within one interval. Extracted so it is testable without spawning.

- [ ] **Step 1: Write the failing test**

Add to the bottom of `src/enemy.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    /// The authored x positions of every hoverer in the corridor.
    const AUTHORED_X: [f32; 6] = [-9.0, 9.0, -11.0, 11.0, -12.0, 12.0];

    #[test]
    fn the_old_position_based_stagger_was_always_zero() {
        // Documents the bug this replaced: every authored hoverer sat at a
        // whole-numbered x, so the modulo produced no offset at all and they
        // fired in perfect lockstep.
        for x in AUTHORED_X {
            assert_eq!((x.abs() % 1.0) * 0.5, 0.0);
        }
    }

    #[test]
    fn stagger_phase_spreads_hoverers_across_the_interval() {
        let mut rng = rand::rng();
        let phases: Vec<f32> = (0..AUTHORED_X.len())
            .map(|_| stagger_phase(&mut rng, ATTACK_INTERVAL).as_secs_f32())
            .collect();

        // Every phase lands inside one interval...
        for phase in &phases {
            assert!(
                (0.0..ATTACK_INTERVAL).contains(phase),
                "phase {phase} outside [0, {ATTACK_INTERVAL})"
            );
        }

        // ...and they are not all the same value, which was the actual bug.
        let first = phases[0];
        assert!(
            phases.iter().any(|p| (p - first).abs() > f32::EPSILON),
            "all phases identical: {phases:?}"
        );
    }
}
```

- [ ] **Step 2: Run it and watch it fail**

Run: `cargo test --bin bevytestgame enemy::tests`

Expected: FAIL — `cannot find function 'stagger_phase' in this scope`. The first test passes (it documents the old bug); the second does not compile yet.

- [ ] **Step 3: Add the helper**

Add near the other free functions in `src/enemy.rs`:

```rust
/// A random starting point within one attack interval.
///
/// Staggering is done by *phase*, not by interval. Varying the interval - which
/// is what the position-based version did - makes some hoverers permanently
/// slower than others and lets them drift back into sync. Offsetting where each
/// one starts within an identical interval keeps the fire rate uniform and the
/// timing spread permanently.
fn stagger_phase(rng: &mut impl Rng, interval: f32) -> Duration {
    Duration::from_secs_f32(rng.random_range(0.0..interval))
}
```

Add `use std::time::Duration;` to the imports at the top of the file.

- [ ] **Step 4: Use it at the spawn site**

Replace the `attack_timer` construction in the `EnemyKind::Hoverer` arm:

```rust
Hoverer {
    home: position,
    // Identical interval for every hoverer, but each starts at a different
    // point in it, so a row of them does not fire in lockstep.
    attack_timer: {
        let mut timer = Timer::from_seconds(ATTACK_INTERVAL, TimerMode::Repeating);
        timer.set_elapsed(stagger_phase(&mut rand::rng(), ATTACK_INTERVAL));
        timer
    },
},
```

- [ ] **Step 5: Run and verify it passes**

Run: `cargo test --bin bevytestgame enemy::tests`

Expected: 2 passed.

---

## Task 5: Hoverers become kinematic

`hover_and_aim` writes `translation` and calls `look_at` every frame on a body declared `RigidBody::Static`. Avian assumes static bodies do not move: it churns the broad phase and gives no proper collision response. `Kinematic` is the correct declaration for a body moved by script rather than by the solver.

**Files:**
- Modify: `src/enemy.rs` — the `EnemyKind::Hoverer` spawn arm

**Interfaces:**
- Consumes: nothing new.
- Produces: no API change. Hoverer entities carry `RigidBody::Kinematic` instead of `RigidBody::Static`.

- [ ] **Step 1: Change the body type**

In the `EnemyKind::Hoverer` arm, replace the `RigidBody::Static` line and its comment:

```rust
// Kinematic, not static: it holds its position by script rather than by
// simulation, and a body that moves every frame must say so. Avian treats
// statics as never moving, so writing a Transform onto one churns the
// broad phase and produces no proper collision response.
RigidBody::Kinematic,
Collider::sphere(0.6),
```

- [ ] **Step 2: Confirm shots still connect**

Run: `cargo run`

Click to capture the cursor, walk toward the first hoverer and shoot it. Expected: hitmarker appears, hurt sound plays, it dies and leaves a corpse. A kinematic body is still a raycast target, so nothing about hitscan changes — this step is confirming that, not hoping for it.

- [ ] **Step 3: Confirm the corpse still falls**

Kill a hoverer and watch it. Expected: it is flung away and tumbles. `on_enemy_died` inserts `RigidBody::Dynamic`, which overwrites `Kinematic` exactly as it previously overwrote `Static`.

---

## Task 6: Share the impact assets

`spawn_impact` builds a fresh `StandardMaterial` and a fresh quad `Mesh` for every impact. The repeater fires ten times a second, so that is ten asset creations and ten destructions per second, each a unique bind group that cannot batch with its neighbours. `ProjectileAssets` and `PickupAssets` already show the right pattern; impacts are the one place that missed it.

**Files:**
- Modify: `src/weapons/firing.rs`
- Modify: `src/weapons/mod.rs` (register the startup system)

**Interfaces:**
- Consumes: nothing new.
- Produces: `firing::ImpactAssets { mesh: Handle<Mesh>, material: Handle<StandardMaterial> }` — a `Resource` initialised at `Startup` by `firing::init_impact_assets`. `spawn_impact` changes signature from `(&mut Commands, &mut Assets<Mesh>, &mut Assets<StandardMaterial>, Vec3, Vec3)` to `(&mut Commands, &ImpactAssets, Vec3, Vec3)`.

- [ ] **Step 1: Add the resource and its initialiser**

In `src/weapons/firing.rs`, above `spawn_impact`:

```rust
/// Mesh and material shared by every impact mark.
///
/// Built once rather than per hit. A material per impact means a unique bind
/// group per impact, which cannot batch with anything - and at the repeater's
/// ten shots a second it is ten asset creations and ten destructions every
/// second for marks that live 0.15s. Same reasoning as `ProjectileAssets`.
#[derive(Resource)]
pub struct ImpactAssets {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

pub fn init_impact_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(ImpactAssets {
        mesh: meshes.add(Rectangle::new(IMPACT_SIZE, IMPACT_SIZE)),
        material: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.85, 0.4),
            // Unlit and emissive so it reads as a flash rather than a sticker.
            unlit: true,
            ..default()
        }),
    });
}
```

- [ ] **Step 2: Rewrite spawn_impact to use it**

```rust
fn spawn_impact(commands: &mut Commands, assets: &ImpactAssets, position: Vec3, normal: Vec3) {
    commands.spawn((
        Name::new("Impact"),
        Impact(Timer::from_seconds(IMPACT_LIFETIME, TimerMode::Once)),
        Mesh3d(assets.mesh.clone()),
        MeshMaterial3d(assets.material.clone()),
        // Lifted very slightly off the surface, or it z-fights with the wall.
        Transform::from_translation(position + normal * 0.01).looking_to(normal, Vec3::Y),
    ));
}
```

- [ ] **Step 3: Update the caller**

In `fire`, replace the `mut meshes: ResMut<Assets<Mesh>>` and `mut materials: ResMut<Assets<StandardMaterial>>` parameters with:

```rust
impact_assets: Res<ImpactAssets>,
```

and change the call site to:

```rust
spawn_impact(
    &mut commands,
    &impact_assets,
    origin + direction * hit.distance,
    hit.normal,
);
```

Removing two `ResMut<Assets<_>>` parameters also means `fire` no longer needs `#[allow(clippy::too_many_arguments)]` if it drops to seven or fewer — check and remove the attribute if so.

- [ ] **Step 4: Register the initialiser**

In `src/weapons/mod.rs`, in `WeaponsPlugin::build`, add before the `Update` systems:

```rust
.add_systems(Startup, firing::init_impact_assets)
```

- [ ] **Step 5: Verify**

Run: `cargo clippy --all-targets -- -D warnings` — expected: clean.

Run: `cargo run`, capture the cursor, and empty the repeater into a wall. Expected: yellow impact flashes appear and fade exactly as before.

---

## Task 7: Make the sync point on the melee/fire edge explicit

> **Premise corrected during execution.** This task was written believing `.chain()` orders systems without flushing the command queue, so `start_melee`'s queued `MeleeSwing` insert would be invisible to `fire` in the same frame and a player could swing and shoot from one input. That was wrong. `ScheduleBuildSettings::auto_insert_apply_deferred` defaults to `true`, and both `start_melee` and `resolve_melee` take `Commands`, so Bevy had already placed a sync point on the `resolve_melee → fire` edge. **There was no bug**, and gating by component presence held.
>
> The task still runs, with its purpose changed: place the sync point explicitly where Bevy would have placed it anyway (verified, so it costs nothing), comment it with the real mechanism, and add a test demonstrating flush semantics on toy systems with the setting disabled. The ECS lesson stands — it is simply about when Bevy inserts sync points for you and how to opt out with `chain_ignore_deferred()`, rather than about a bug.

**Files:**
- Modify: `src/weapons/mod.rs`

**Interfaces:**
- Consumes: nothing new.
- Produces: no API change. `ApplyDeferred` is inserted into the existing `Update` chain between `melee::start_melee` and `firing::fire`.

- [ ] **Step 1: Insert the flush**

In `WeaponsPlugin::build`, in the chained `Update` tuple, place `ApplyDeferred` between the melee systems and `firing::fire`:

```rust
melee::start_melee,
melee::resolve_melee,
// Commands are queued, not applied, so `.chain()` alone does not make
// `MeleeSwing` visible to the systems after it - `fire` would still match
// `Without<MeleeSwing>` on the frame a swing began, and you would get a
// shot and a swing from one frame's input. An explicit flush is what makes
// gating-by-component-presence hold within a single schedule.
ApplyDeferred,
firing::fire,
```

`ApplyDeferred` is in the Bevy prelude, so no new import is needed.

- [ ] **Step 2: Verify the ordering is legal**

Run: `cargo run`

Expected: no panic. Bevy validates schedule ordering at startup and would report an ambiguity or cycle here if the placement were wrong.

- [ ] **Step 3: Confirm the behaviour by hand**

Capture the cursor, then press V and left-click on the same frame (press them together). Expected: the melee swing plays and **no shot is fired**. Before this change, both happened.

- [ ] **Step 4: Confirm melee still ends cleanly**

Swing melee, wait for it to finish, then fire. Expected: firing works normally again once the swing completes.

---

## Task 8: FPS diagnostics

Phase 6 raises enemy counts to 110 and justifies each mitigation against a measurement. That is impossible without a frame-time readout, so it lands here.

**Files:**
- Create: `src/diagnostics.rs`
- Modify: `src/main.rs`

**Interfaces:**
- Consumes: `bevy::diagnostic::{FrameTimeDiagnosticsPlugin, DiagnosticsStore}`.
- Produces: `diagnostics::GameDiagnosticsPlugin` — a `Plugin` that registers `FrameTimeDiagnosticsPlugin` and an F3-toggled on-screen FPS readout.

- [ ] **Step 1: Write the module**

```rust
//! Frame-rate readout, toggled with F3.
//!
//! Exists so performance claims can be checked rather than asserted. The horde
//! work raises enemy counts well past what the current systems were written
//! for, and every mitigation there is meant to be justified against a number.
//!
//! On screen rather than logged: a hitch while a wave spawns is something you
//! see and then want the number for, which is no use if it scrolled past in a
//! terminal three seconds ago.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;

pub struct GameDiagnosticsPlugin;

impl Plugin for GameDiagnosticsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .add_systems(Startup, spawn_readout)
            .add_systems(Update, (toggle_readout, update_readout));
    }
}

#[derive(Component)]
struct FpsText;

fn spawn_readout(mut commands: Commands) {
    commands.spawn((
        Name::new("FpsText"),
        FpsText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        // Top right, clear of the crosshair and both bottom-corner readouts.
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.0),
            right: Val::Px(12.0),
            ..default()
        },
        // Off by default: it is a tool, not part of the game.
        Visibility::Hidden,
    ));
}

fn toggle_readout(
    keys: Res<ButtonInput<KeyCode>>,
    mut readouts: Query<&mut Visibility, With<FpsText>>,
) {
    if !keys.just_pressed(KeyCode::F3) {
        return;
    }

    for mut visibility in &mut readouts {
        *visibility = match *visibility {
            Visibility::Hidden => Visibility::Visible,
            _ => Visibility::Hidden,
        };
    }
}

fn update_readout(
    diagnostics: Res<DiagnosticsStore>,
    mut readouts: Query<(&mut Text, &Visibility), With<FpsText>>,
) {
    let Some(fps) = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|fps| fps.smoothed())
    else {
        return;
    };

    for (mut text, visibility) in &mut readouts {
        // Formatting a string every frame for a hidden node is pure waste.
        if *visibility == Visibility::Hidden {
            continue;
        }
        **text = format!("{fps:.0} fps");
    }
}
```

- [ ] **Step 2: Register it**

In `src/main.rs`, add `mod diagnostics;` with the other module declarations, and add `diagnostics::GameDiagnosticsPlugin,` to the plugin tuple.

- [ ] **Step 3: Verify**

Run: `cargo run`

Press F3. Expected: an fps figure appears top-right. Press F3 again — it disappears. Note the idle figure; it is the Phase 6 baseline.

- [ ] **Step 4: Record the baseline**

Add the observed figure to the spec's Performance section as the starting point, so Phase 6 has something to compare against:

```markdown
Baseline before any horde work, measured on an RX 7900 XTX at 2560x1440
with the shipped three waves: <observed> fps idle.
```

---

## Task 9: Phase 1 checkpoint

**Files:** all of the above.

- [ ] **Step 1: Full verification**

Run each and confirm:

```bash
cargo clippy --all-targets -- -D warnings
```
Expected: clean.

```bash
cargo test
```
Expected: 12 passed, 0 failed.

```bash
cargo run
```
Expected: game runs, F3 shows fps, shooting and melee behave as described in Tasks 5–7.

- [ ] **Step 2: Commit the phase**

One commit for the whole phase, grouping the like work:

```bash
git add -A
git commit -m "Add verification foundations and clear known correctness bugs

Establishes the loop later phases depend on: a headless test harness,
characterisation tests for the pure weapon logic, a clippy -D warnings
gate, and an F3 frame-rate readout to measure the horde work against.

Fixes three real bugs found while reading:
- hoverer stagger was always zero, because every authored hoverer sits at
  a whole-numbered x. Staggering now varies phase rather than interval,
  so the fire rate stays uniform and the spread is permanent.
- hoverers were RigidBody::Static but written every frame, churning
  Avian's broad phase. Now Kinematic.
- impacts allocated a mesh and material per hit, ten times a second under
  the repeater. Now a shared resource, matching ProjectileAssets.

Also writes out the sync point on the melee/fire edge explicitly. The
melee-and-shoot-from-one-input bug this phase set out to fix turned out
not to exist: auto_insert_apply_deferred defaults to true, so Bevy had
already placed a sync point there. The explicit ApplyDeferred lands on
the same edge and costs nothing, and the comment now documents the real
mechanism."
```

---

## Self-Review

**Spec coverage for Phase 1.** The spec's *Correctness fixes* section lists three items — kinematic hoverers (Task 5), shared impact assets (Task 6), clippy clean (Task 1) — all covered. *Testing* is covered by Tasks 2 and 3 for pure functions and the harness; headless `App` tests for the `Damage → Died` chain are deliberately deferred to Phase 4, when `DeathBehaviour` changes that code anyway and testing it twice would be waste. *Agent-driven development* is covered by Tasks 1 and 8 plus the commit rule. The *ECS learning objectives* table maps command-application timing to Task 7; storage, relationships, required components and parallel iteration all belong to later phases and are noted as such in the roadmap.

**Deliberately not in Phase 1.** The workspace split, `GameState`, all data-driven work, all balance changes, and all horde perf. Each gets its own plan.

**Type consistency.** `ImpactAssets` fields (`mesh`, `material`) are used identically in Tasks 6.1 and 6.2. `stagger_phase(&mut impl Rng, f32) -> Duration` is defined in Task 4.3 and called with matching types in 4.1 and 4.4. `test_app()` and `advance()` are defined in Task 2.1 and used with matching signatures in 2.3.

**Known gap, accepted.** Task 7's verification is manual — pressing two keys on one frame is awkward to assert in a headless test, because it needs the weapons plugin's full schedule plus an asset server. It becomes cheaply testable in Phase 4 once weapons load from a registry, and gets a test then.

## Execution notes

Recorded during execution, because the pattern matters more than any single entry: **five of the nine tasks turned up defects in this plan.** The prewritten code in a plan document reads as verified but is only desk-checked, and implementers working against a real compiler found the errors faster than review of the plan ever would have.

- **Task 1** — the file list of clippy warnings was stale; a ninth existed at `ragdoll.rs:155`.
- **Task 2** — the test harness could not work. `Time::advance_by` is overwritten by `TimePlugin`'s `time_system` in `First`; then `Time<Virtual>` clamps a frame to a 250ms `max_delta`; then the *first* update reports zero delta regardless, because `Time<Real>` measures against a previous instant that does not yet exist. Three separate traps in eight lines.
- **Task 3** — the characterisation tests all sampled phase boundaries, so the easing curve could be changed from cubic to sextic with every test still passing.
- **Task 6** — the claim that removing two parameters would drop `fire` below clippy's argument threshold was wrong; it went 11 → 10 against a limit of 7.
- **Task 7** — the bug the task existed to fix did not exist. See the note on that task.

**Consequence for Phases 2-6:** write plans as requirements plus verification criteria, not as prewritten implementations. State what must be true and how to prove it; let the implementer derive the code against a compiler. Prewritten-but-wrong code cost more fix rounds than no code would have.
