# bevytestgame

A Bevy 0.19 first-person shooter. Began as a structural recreation of
[Kenney's Starter Kit FPS](https://github.com/KenneyNL/Starter-Kit-FPS)
(originally Godot) and has grown its own movement, enemies and level design.
Assets are Kenney's, CC0.

## Running

```bash
cargo run
```

`cargo run --features dev` links Bevy dynamically for much faster rebuilds and
watches `assets/`, so editing a `.weapon.ron` updates the running game. Never
ship a build made with it — the binary needs `bevy_dylib.dll` beside it.

**Controls** — WASD move, Space jump (double in air), Shift dash (3 charges),
left mouse fire, V melee, R reload, E switch weapon, click to capture the
cursor, Escape to release.

## Layout

```
src/
├── main.rs         assembly only — the whole game's shape on one screen
├── combat.rs       Health, Damage/Died/HitLanded events
├── audio.rs        one-shot playback
├── checkpoint.rs   where the player returns to
├── atmosphere.rs   sky, sun, ambient, fog palette
├── animation.rs    character clip graph and playback
├── projectile.rs   travelling shots
├── ragdoll.rs      dead chasers break into jointed bodies
├── player.rs       spawn, look, Tnua movement, dash, death
├── enemy.rs        hoverer and chaser behaviours, corpses
├── encounter.rs    the corridor and its waves
├── level.rs        monolith, shared materials, block helper
├── pickup.rs       ammo drops
├── hud.rs          health, ammo, dash, crosshair, hitmarker, damage flash
└── weapons/
    ├── asset.rs    Weapon asset + RON loader
    ├── firing.rs   hitscan, recoil, impacts
    ├── melee.rs    swing state and viewmodel animation
    ├── reload.rs   ammo pools and reloading
    └── viewmodel.rs held model, sway, switching
```

One module per feature, each a `Plugin` owning its own components and systems.
Dependencies point one way — `combat`, `audio`, `checkpoint` and `atmosphere`
import nothing from the crate — and there are no cycles.

## Key ideas

**Nothing calls anything.** Firing triggers `Damage` at whatever the ray hit;
`combat.rs` applies it to anything with `Health` and knows nothing about
weapons or enemies. A new damage source needs no changes to combat, and a new
damageable thing needs none to weapons. `Died` is separate so each feature
decides what dying means: enemies become corpses, the player returns to a
checkpoint, and `pickup.rs` rolls loot — three independent observers on one
event, none aware of the others.

**Components are state.** Removing `Enemy` on death disables every behaviour at
once, because behaviour systems require both a behaviour component *and*
`Enemy`. `Reloading` and `MeleeSwing` gate firing purely by existing —
`Without<Reloading>` means a reloading player is not in the query, so there is
no flag to leave stale. `RisingSection` is removed on arrival, which is also
what stops it rising.

**Data over code.** Weapons are `.weapon.ron` files defining stats, model,
ammo kind, magazine and reload time. Nothing marks a weapon "automatic" —
holding fire with a 0.1s cooldown *is* automatic; 0.25s is semi-auto.

**Assets are definitions, components are instances.** `Weapon` is shared and
immutable; how many rounds are in *your* gun lives in a `WeaponSlot`, and
reserves pool by `AmmoKind` in an `AmmoPouch`, so two weapons chambered alike
draw from one supply.

## Level

A corridor rather than an arena. You start on a walkway flanked by floating
ledges; clearing everything on it raises the next section out of the dark
ahead, higher and closer to the monolith. Gaps between sections need a double
jump and a dash — which is what makes arriving feel like progress.

The monolith is 260 units tall at 300 units out. At that range the fog leaves
only a silhouette, which is all of it that should be visible: it is a direction
to walk in, not a place you can reach.

Fog density is tuned to that scale (`0.006`). The value that suited a 30-unit
arena erased the monolith completely.

## Characters

The model and its clips are **separate glTF files**, converted one-for-one from
Kenney's FBX pack (see `tools/README.md`). Merging them in Blender means moving
actions between armatures, which silently produces clips that report as playing
and deform nothing.

Separate files work because Bevy binds a clip to a skeleton by hashing each
bone's **name path**, so two exports of the same rig match. The catch: Bevy only
annotates a skeleton when *that file* contains animations, so a model exported
without clips arrives as plain entities. `animation.rs` annotates the rig itself,
reproducing the loader's rule.

Gameplay never touches an `AnimationPlayer`. It writes a `CharacterAction`;
`animation.rs` finds the player and makes it match.

## Known limitations

- **Chasers do not path-find.** They walk straight at you and will press into a
  wall rather than go around. Fine in an open corridor; the first thing to
  replace if levels gain corners.
- **No `GameState`.** Systems tolerate unloaded assets by skipping, which is
  enough at this size. The moment there is a menu or a pause, add one.
- **The level is code, not data.** `WAVES` in `encounter.rs` is a `const` array.
  The consistent next step is a RON level asset in the same style as weapons.
- **Projectiles have no impact effect.** `spawn_impact` is private to
  `weapons/firing.rs`; sharing it properly means lifting it somewhere common.
- **glTF import logs `Unknown vertex attribute COLOR_1`** at startup. The Kenney
  mesh carries a second vertex-colour set Bevy does not use. Harmless.
- **Ragdoll joint limits are uniform.** Every joint is a spherical joint with
  the same swing/twist limits; a real knee is a hinge. At this fidelity the
  difference does not read. Hoverers still die as a single tumbling body.
