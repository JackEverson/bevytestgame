# Game Template Design

**Date:** 2026-07-30
**Status:** Approved for planning

## Purpose

Turn `bevytestgame` from one corridor shooter into a reusable template. Starting
game #2 should mean creating a new binary crate that depends on `game_core`,
writing new content `.ron` files, and only writing Rust for mechanics that
genuinely do not exist yet.

Three things are being done at once, and the order matters:

1. **Split** the crate into `game_core` (mechanism) and `game` (this shooter).
2. **Add a menu and game states**, which every game needs and which changes how
   every plugin registers its systems.
3. **Rework balance and scale** — bigger arenas, longer ranges, denser hordes.

The state work must land before the content work, because it moves nearly every
spawn out of `Startup`.

## Non-goals

- No genre decision. The template must support a fast shooter and a slow horror
  game without preferring either.
- No stamina system, no new movement verbs. The design must make them *cheap to
  add later from the game crate*; it does not add them now.
- No networking, no save games beyond a settings file.
- **No pathfinding.** Chasers still walk in straight lines. See
  *Pathfinding (deferred)* below — the seam for adding it is in scope, the
  implementation is not.
- No enemy types beyond the existing two. The goal is that adding a third is
  easy, not that the template ships with a menagerie.

## Architecture

### Workspace

```
bevytestgame/
├── Cargo.toml              workspace root
├── assets/                 stays at root; `cargo run -p game` resolves it
│   ├── player.controls.ron    Tnua movement config
│   ├── tuning.ron             health, damage, ranges, intervals
│   ├── weapons/*.weapon.ron
│   └── levels/corridor.level.ron
└── crates/
    ├── game_core/          library — mechanism
    └── game/               binary — this corridor shooter
```

### What goes where

**`game_core`** — moved intact: `combat`, `audio`, `checkpoint`, `projectile`,
`animation`, `ragdoll`, `weapons`.

New or extracted into core:

| Module | Contents |
|---|---|
| `state` | `GameState` enum, the `Settings` resource and its RON persistence |
| `ui` | Button widget helper, hover/press styling, click event |
| `controller` | `PlayerLook`, look/apply_look, `MovementIntent`, `JumpBudget`, `DashCharges` |
| `enemy` | `Enemy` marker, `WaveMember`, `EnemyRegistry`, `DeathBehaviour`, corpse/death/cull, ragdoll budget |
| `hud` | Widget components and their update systems |

**`game`** — the `PlayerControls` scheme enum, the intent→action glue, `level`,
`atmosphere`, Hoverer/Chaser behaviours, the encounter driver, and the menu
screens.

### The two seams that matter

**`MovementIntent`.** Core reads WASD and yaw and writes
`{ direction: Vec3, jump: bool, dash: bool }`. The game crate's system reads it
and fires its own scheme's actions — roughly 40 lines.

The indirection is the whole point, and it needs no speculative fields to earn
its keep. A stamina game adds a `Stamina` component and a system ordered *between*
core's intent-writing and the game's action system, mutating the intent in place —
zeroing `dash` when drained, scaling `direction` when exhausted. Core never learns
stamina exists, and nothing had to be designed in advance for it.

A game needing a genuinely new verb (slide, wall-run) adds a variant to its own
scheme enum, which is why the enum lives game-side.

No field is added to `MovementIntent` until something reads it.

**`EnemyRegistry`.** Core cannot know what a "hoverer" is, but levels-as-data
need to name enemies. Core holds a resource mapping `&str → spawn fn`; `game`
registers `"hoverer"` and `"chaser"` at startup. The level RON says
`("hoverer", (-9, 6, -14))`. This is what makes levels data rather than code.

### Movement config

`PlayerControlsConfig` is already `Asset + Serialize + Deserialize` — the
`TnuaSchemeConfig` trait requires Serde unconditionally, and
`TnuaControllerPlugin` already calls `init_asset::<S::Config>()`. Only a RON
loader is missing: a copy of the existing `WeaponLoader` with extension
`.controls.ron`. `spawn_player` then loads the config instead of constructing it.
Hot-reload comes free under `--features dev`.

This is what makes "high-paced vs slow and heavy" a data swap. Setting dash
charges to 0 removes dashing entirely.

## Enemy extensibility

**No concrete enemy lives in core.** Hoverer and Chaser are game-crate code and
serve as the two reference implementations — one static ranged attacker, one
mobile melee attacker — chosen to cover opposite ends so a third type has a
nearby example whichever way it leans.

Adding an enemy type must require exactly three things, all in the game crate:

1. A behaviour component and the system that drives it, querying
   `(&MyBehaviour, ...), With<Enemy>`.
2. A spawn function registered into `EnemyRegistry` under a string id.
3. A reference to that id from a level `.ron`.

Nothing in core changes, and no existing enemy is touched.

Two things in the current code block this and are corrected as part of the split:

- **`EnemyKind` is a closed enum** with a `match` inside `spawn_enemy`. Adding a
  type means editing shared code. The registry replaces it.
- **`on_enemy_died` special-cases chasers** with `if chasers.get(...).is_ok()` to
  decide ragdoll versus single-body corpse. That is a game-specific branch inside
  what is becoming core death handling. It is replaced by a `DeathBehaviour`
  component (`Ragdoll` or `Corpse`) that each spawn function attaches, so core
  reads a component instead of asking what kind of enemy it is — the same
  "components are state" pattern the codebase already uses elsewhere.

## Pathfinding (deferred)

Corners may be added to levels later. When they are, the intended answer is a
**flow field, not a navmesh**, and specifically because of the horde: per-agent
A* costs O(agents × path), which is the pathological case for 110 chasers
converging on one target. A flow field is one BFS out from the player over a
grid that every chaser samples, costing the same whether there are 10 agents or
500.

It is also cheap to build once levels are data: sections are boxes, so "is this
cell walkable" is "is it inside some section's footprint". No bake step, no
authoring, and the gaps between sections become impassable cells for free.
Estimated 200–300 lines plus tests.

**Not built now.** There are no corners yet, and a flow field for a level without
them is untested complexity. What *is* in scope is the seam: `chase_and_strike`
must obtain its steering direction through a single indirection rather than
computing `flat.normalize()` inline, so the flow field later replaces one
function and touches nothing else.

Known limits to record before anyone relies on it: a 2D grid cannot represent two
walkable surfaces at the same XZ, so ledges directly above the walkway would need
handling (current ledges are offset, so this does not bite today); and flow
fields assume a single shared target, so patrol routes or pathing-to-cover would
need a navmesh instead.

## Game states and menu

```rust
pub enum GameState { MainMenu, Settings, Playing, Paused, GameOver }
```

Main menu offers Start Game, Settings, Quit. Escape in `Playing` opens Paused.

**The pervasive change:** every spawn currently in `Startup` moves to
`OnEnter(GameState::Playing)`, with matching `OnExit` cleanup so starting a
second time works. This affects `spawn_player`, `spawn_monolith`, `spawn_hud`,
`start_first_section`, and the `WaveProgress` reset. Behaviour systems gain
`.run_if(in_state(GameState::Playing))` so a paused game stops simulating.

Asset-loading systems (`load_character_animations`, `init_level_materials`,
`init_projectile_assets`, `init_pickup_assets`) stay in `PreStartup`/`Startup` —
they build shared handles and should not be redone per playthrough.

**Cursor grab becomes state-driven.** Today `grab_cursor` locks on any left
click, which would grab the cursor when clicking "Start Game". It becomes: locked
on entering `Playing`, released on leaving it. Escape is repurposed from
"release cursor" to "open pause menu".

**Settings** — mouse sensitivity, master volume, FOV, fullscreen. Backed by a
`Settings` resource persisted as RON. `LOOK_SENSITIVITY` stops being a `const`
and becomes a field, which forces the settings path to work end to end rather
than being a screen with dead controls.

The settings file is written to a platform config directory, **not** into
`assets/`. Under `--features dev` the asset folder is watched, so saving settings
there would fire an asset-reload event on every write. Writes are also
best-effort: a failure to persist logs a warning and leaves the in-memory
settings applied, because being unable to write a config file is not a reason to
interrupt play.

## Balance

### Ranges

Range increases 5×. **Spread must scale with it**: the cone half-angle is
`atan(spread / max_distance)`, so leaving spread alone would make every weapon
5× tighter.

| Value | Now | New | Reason |
|---|---|---|---|
| Repeater `max_distance` | 10 | 50 | matches hoverer exactly |
| Repeater `spread` | 0.5 | 2.5 | preserves cone angle |
| Blaster `max_distance` | 10 | 25 | shotgun stays close-range |
| Blaster `spread` | 1.0 | 2.5 | preserves cone angle |
| Hoverer `ATTACK_RANGE` | 12 | 50 | parity with the repeater |

The blaster deliberately does not reach 50. Shorter than the hoverer means it
still cannot out-range them, so the anti-cheese requirement holds while the two
weapons stay tactically distinct.

### Damage

| Value | Now | New | Reason |
|---|---|---|---|
| `ENEMY_DAMAGE` | 5.0 | 2.0 | two hoverers → 40 dps → 2.5s TTK |
| `ATTACK_INTERVAL` | 0.10 | 0.10 | unchanged — the high rate is wanted |
| Hoverer stagger | `(x.abs() % 1.0) * 0.5` | spawn counter | currently 0.0 for every authored hoverer, so they fire in lockstep |
| `CHASER_DAMAGE` | 12 | 6 | halved because contact is now instant |
| `CHASER_ATTACK_INTERVAL` | 1.2 | 0.5 | 12 dps sustained; five touching is 60 dps |
| First chaser hit | after 1.2s | on contact | timer starts finished rather than reset |

Chasers currently call `attack_timer.reset()` while closing, so arriving in reach
grants a free 1.2s. The new behaviour damages on the frame contact is made, then
repeats every 0.5s while still touching.

With denser waves, total incoming damage scales with how many enemies are in
range at once. Player health stays at 100; if hordes prove too lethal the knob to
turn is a cap on simultaneous attacking chasers, not a health increase.

### Arena scale

Geometry scales **3×** while range scales 5×, deliberately: engagements read as
longer-ranged within a bigger space. Move speed stays 15 so traversal time does
not balloon.

| Value | Now | New |
|---|---|---|
| `WALKWAY_WIDTH` | 12 | 36 |
| Section length | ~48 | ~150 |
| Section Z spacing | ~58 | ~190 |
| Monolith Z | −300 | −1000 |
| `FOG_DENSITY` | 0.006 | 0.002 |
| Shadow `maximum_distance` | 320 | 1000 |

Fog density scales inversely with distance so the current look is preserved
exactly — same image, bigger world. The existing atmosphere is confirmed as
correct and is not being redesigned.

`CORRIDOR_SAFE_EXTENT` in the player crate is currently a hardcoded 4.0
documented as "half the walkway width" while the walkway is 12. It becomes
derived from the level data rather than duplicated.

### Waves

Five waves, escalating, weighted toward chasers, with the final wave at 100+.

| Wave | Enemies |
|---|---|
| 0 | 8 |
| 1 | 20 |
| 2 | 40 |
| 3 | 70 |
| 4 | 110 |

Authored in `corridor.level.ron`, not as a `const` array. Positions are generated
from a spawn-region description (a box plus a count) rather than listed
individually — listing 110 positions by hand is not authoring, it is data entry.

## Performance

100+ animated characters is a real workload: 100 skinned skeletons with
`AnimationPlayer`s, 100 dynamic capsules colliding with each other, 100 steering
queries per frame. This is treated as a measurement-gated task, not a fixed set
of changes.

Mitigations in the order they will be reached for:

1. **Ragdoll budget.** `MAX_CONCURRENT_RAGDOLLS = 8`. Beyond that, dead chasers
   fall back to the single-body corpse path that already exists for hoverers.
   Cheap, and it degrades invisibly.
2. **Animation LOD.** Only drive `CharacterAction` for characters within a
   distance threshold or on screen.
3. **Staggered spawning.** Spawn a wave over several frames so its arrival does
   not hitch.
4. **Chaser-vs-chaser collision layer.** Letting them pass through each other
   removes the dominant solver cost, and for a horde arguably looks better —
   they merge into a mass rather than jostling.

`FrameTimeDiagnosticsPlugin` lands before any of this, so each mitigation can be
justified by a measurement rather than a guess. No frame-rate target is committed
to in this document; the target is set once a baseline exists.

## Correctness fixes

Folded in because the surrounding code is being touched anyway:

- **Hoverers are `RigidBody::Static` but written every frame.** `hover_and_aim`
  moves a static body 60×/sec, which churns the broad phase and gives no proper
  collision response. Becomes `Kinematic`.
- **`spawn_impact` allocates a fresh mesh and material per impact.** At the
  repeater's 10 shots/sec this is constant asset churn and a unique bind group
  per impact, defeating batching. Moves to a shared `ImpactAssets` resource,
  matching what `ProjectileAssets` and `PickupAssets` already do, and lifts to
  core so projectiles can use it too.
- **Clippy warnings.** Eight, all cosmetic; two auto-fixable. Cleared so
  `-D warnings` can become a gate.

## Testing

Tests matter more here than in a typical hobby project: they are the only way an
agent can verify a change without a human watching a screen.

**Pure functions** — `swing_pose` phase boundaries, `choose_kind` weighting,
`AmmoPouch::take` partial draws, `Weapon::model_rotation` degree conversion,
spread cone geometry, and the hoverer stagger actually producing distinct offsets.

**Headless `App` tests** — build an `App` with the plugin under test, run
`update()`, assert on the world:

- `Damage` → `Died` → corpse, loot roll, and ragdoll all fire independently
- A killed wave advances `WaveProgress` and raises the next section
- Reload from a partially stocked pouch draws the right amount
- Entering `Playing` spawns the player; leaving it despawns cleanly with nothing
  orphaned
- The ragdoll budget falls back to single-body corpses past its limit

**Not tested** — rendering, audio output, and anything requiring a GPU. Tests
must run headless in CI.

## ECS learning objectives

This project exists to learn Rust and Bevy, with ECS specifically called out. So
where two solutions are close in quality, the plan takes the one that teaches an
ECS concept, and names the concept. Where the ECS-idiomatic route is genuinely
worse, that gets said too — knowing where a pattern stops applying is part of
learning it.

Concepts deliberately exercised, each attached to work that needs doing anyway:

| Concept | Where it lands |
|---|---|
| Component storage (table vs sparse set) | The horde perf work — see below |
| Relationships | Wave membership |
| Required components | Enemy and player spawn |
| Command application timing | The one-frame gating gap |
| Parallel iteration | Chaser steering at 110 agents |
| States and scoped entities | The menu work |
| Change detection | Already used well; extended to the HUD |

### Archetype moves and the "components are state" pattern

The codebase leans hard on gating by component presence: `Reloading` and
`MeleeSwing` toggle on the player, and death removes `Enemy`, `Health`,
`CharacterAction`, `LockedAxes`, `RigidBody` and `Collider`. This is idiomatic and
reads well, and at current scale it is free.

It stops being free at 110 chasers. Adding or removing a component moves an entity
to a different archetype, copying its component data into new table storage. A
wave wipe becomes 110 archetype moves in one frame, each copying everything the
entity owns.

The fix is not to abandon the pattern. Bevy has
`#[component(storage = "SparseSet")]` for exactly this case: components toggled
frequently, queried less often than they change. Insert and remove become O(1)
with no table copy. Candidates are `Reloading`, `MeleeSwing`, `RisingSection`, and
the death-path markers.

This is measured, not assumed — the diagnostics land first, and storage changes
are justified against numbers.

### Wave membership as a relationship

`WaveMember(usize)` is an index, and clearing is a query that filters every living
enemy and counts matches. Bevy relationships maintain the reverse side
automatically, so a `WaveMember` → `Wave` entity relationship turns "is this wave
clear" into reading whether the wave entity has zero related members — no scan.

This is a better fit *and* a good introduction to relationships, which also
explains what `ChildOf`/`Children` actually are and why `ragdoll.rs` detaching
bones with `remove::<ChildOf>()` works the way it does.

### Command application timing

**Corrected during Phase 1.** This section originally claimed `.chain()` orders
systems without flushing commands, so `commands.insert(MeleeSwing)` in
`start_melee` would be invisible to `firing::fire` in the same frame, letting a
player swing and shoot from one input. That was wrong.

`ScheduleBuildSettings::auto_insert_apply_deferred` defaults to `true` in Bevy
0.19. During schedule building, any edge whose source system takes `Commands`
gets a sync point inserted automatically — and both `start_melee` and
`resolve_melee` take `Commands`, so the `resolve_melee → fire` edge already had
one. The bug never existed; gating by component presence held.

The lesson survives the correction, and is arguably better for it: sync points
are a thing Bevy inserts *for* you, and the interesting question is when it does
not. The opt-out is `chain_ignore_deferred()`, and `ApplyDeferred` written
explicitly is how you place one yourself. Phase 1 keeps an explicit one on that
edge — verified to land exactly where auto-insertion would have put it, so it
costs nothing — with a comment stating the real mechanism, plus a test
demonstrating flush semantics on two toy systems with the setting disabled.

## Agent-driven development

- `cargo clippy --all-targets -- -D warnings` clean, as a gate.
- `cargo test` runs headless with no GPU.
- **Commits at phase boundaries only**, grouping like work — all the crate-split
  moves in one commit, all the balance retuning in another. Not one commit per
  task.
- `CLAUDE.md` recording build/test/run commands, the core/game boundary rule, and
  the conventions the existing code already follows (one plugin per feature,
  comments explain *why*, data over code).
- The implementation plan decomposed into independently verifiable tasks, each
  with an explicit verification step, so tasks can be executed and checked in
  isolation.

## Risks

- **The core/game seam is being chosen before a second game exists to test it
  against.** This was raised and accepted. `MovementIntent` and `EnemyRegistry`
  are the two places most likely to be wrong; both are small enough to reshape.
- **100+ enemies may not hold frame rate** even with all four mitigations. The
  measurement gate exists so this surfaces early, while wave counts are still a
  one-line change in a data file.
- **The state refactor touches every plugin.** It is sequenced first for exactly
  this reason, but it is the change most likely to produce a broken intermediate
  state, so it wants its own verified milestone before content work starts.
