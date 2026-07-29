//! Ammo dropped by dead enemies.
//!
//! Lives in its own module rather than inside `enemy` because dropping loot is
//! a *reward* decision, not an enemy behaviour: what falls out of a corpse is
//! tuned against how the fight is going, and would change for reasons that have
//! nothing to do with how enemies fly or shoot.
//!
//! It observes `Died` independently of `enemy.rs`, which has its own observer
//! for the same event. Neither knows the other exists - that is what the event
//! boundary buys.

use bevy::prelude::*;
use rand::Rng;

use crate::audio::play_sound;
use crate::combat::Died;
use crate::enemy::Enemy;
use crate::player::Player;
use crate::weapons::{AmmoKind, AmmoPouch};

/// Chance a dead enemy leaves anything at all. Below 1.0 so a drop reads as
/// luck rather than as a tax the game charges itself per kill.
const DROP_CHANCE: f64 = 0.6;
const DROP_AMOUNT: std::ops::Range<u32> = 8..20;

/// How close the player must get. Generous on purpose - having to stand exactly
/// on a pickup is irritating in a game built around moving fast.
const COLLECT_RADIUS: f32 = 2.0;
/// Uncollected drops expire, or a long fight leaves the arena littered.
const PICKUP_LIFETIME: f32 = 45.0;

const BOB_SPEED: f32 = 3.0;
const BOB_HEIGHT: f32 = 0.15;
const SPIN_SPEED: f32 = 1.5;

/// Reference supply used to judge how short of a kind the player is. Roughly a
/// magazine or two - enough that "topped up" and "running dry" are meaningfully
/// different numbers.
const COMFORTABLE_RESERVE: f32 = 60.0;

pub struct PickupPlugin;

impl Plugin for PickupPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, init_pickup_assets)
            .add_systems(Update, (animate_pickups, collect_pickups, expire_pickups))
            .add_observer(drop_on_death);
    }
}

#[derive(Component)]
pub struct AmmoPickup {
    kind: AmmoKind,
    amount: u32,
    life: Timer,
}

/// Shared mesh and one material per kind, built once.
#[derive(Resource)]
struct PickupAssets {
    mesh: Handle<Mesh>,
    shells: Handle<StandardMaterial>,
    cells: Handle<StandardMaterial>,
}

impl PickupAssets {
    fn material(&self, kind: AmmoKind) -> Handle<StandardMaterial> {
        match kind {
            AmmoKind::Shells => self.shells.clone(),
            AmmoKind::Cells => self.cells.clone(),
        }
    }
}

fn init_pickup_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Unlit, so drops stay readable in the fog and shadow the rest of the
    // scene is drowning in. Findability beats realism for a reward.
    let mut unlit = |colour: Color| {
        materials.add(StandardMaterial {
            base_color: colour,
            unlit: true,
            ..default()
        })
    };

    commands.insert_resource(PickupAssets {
        mesh: meshes.add(Cuboid::new(0.35, 0.35, 0.35)),
        shells: unlit(Color::srgb(1.0, 0.65, 0.15)),
        cells: unlit(Color::srgb(0.25, 0.85, 1.0)),
    });
}

/// Rolls a drop when an enemy dies.
///
/// Note this filters `With<Enemy>` for the same reason `enemy.rs` does - `Died`
/// fires for the player too, and a dying player should not fund the fight.
fn drop_on_death(
    died: On<Died>,
    mut commands: Commands,
    assets: Res<PickupAssets>,
    enemies: Query<&GlobalTransform, With<Enemy>>,
    players: Query<&AmmoPouch, With<Player>>,
) {
    let Ok(corpse) = enemies.get(died.entity) else {
        return;
    };

    let mut rng = rand::rng();
    if !rng.random_bool(DROP_CHANCE) {
        return;
    }

    let kind = players
        .single()
        .map(|pouch| choose_kind(pouch))
        .unwrap_or(AmmoKind::Shells);

    let amount = rng.random_range(DROP_AMOUNT);

    commands.spawn((
        Name::new("AmmoPickup"),
        AmmoPickup {
            kind,
            amount,
            life: Timer::from_seconds(PICKUP_LIFETIME, TimerMode::Once),
        },
        Mesh3d(assets.mesh.clone()),
        MeshMaterial3d(assets.material(kind)),
        // Lifted clear of the corpse, which is about to start tumbling.
        Transform::from_translation(corpse.translation() + Vec3::Y * 0.5),
    ));
}

/// Picks a kind, weighted toward whatever the player is shortest of.
///
/// A flat random roll is easy but plays badly: dropping cells when your shotgun
/// is dry reads as the game ignoring you. Weighting inversely to what is held
/// costs three lines and turns drops from noise into a response.
fn choose_kind(pouch: &AmmoPouch) -> AmmoKind {
    let weights: Vec<f32> = AmmoKind::ALL
        .iter()
        .map(|kind| 1.0 / (1.0 + pouch.get(*kind) as f32 / COMFORTABLE_RESERVE))
        .collect();

    let total: f32 = weights.iter().sum();
    let mut roll = rand::rng().random_range(0.0..total);

    for (kind, weight) in AmmoKind::ALL.iter().zip(&weights) {
        if roll < *weight {
            return *kind;
        }
        roll -= weight;
    }

    AmmoKind::ALL[0]
}

/// Bob and spin. Movement is what makes a small object findable in a dark
/// scene - a static cube on dark ground is invisible until you tread on it.
fn animate_pickups(time: Res<Time>, mut pickups: Query<&mut Transform, With<AmmoPickup>>) {
    let elapsed = time.elapsed_secs();

    for mut transform in &mut pickups {
        transform.rotate_y(SPIN_SPEED * time.delta_secs());
        // Phase offset by X position so a cluster of drops does not pulse in
        // unison, which reads as obviously mechanical.
        let phase = elapsed * BOB_SPEED + transform.translation.x;
        transform.translation.y += phase.sin() * BOB_HEIGHT * time.delta_secs();
    }
}

/// Collection by distance rather than by collider and collision events.
///
/// There are only ever a handful of pickups, so a sensor plus event plumbing
/// would be more API surface for no benefit - and a radius is easier to tune
/// than a collider shape when the question is "does this feel grabby enough".
fn collect_pickups(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut players: Query<(&GlobalTransform, &mut AmmoPouch), With<Player>>,
    pickups: Query<(Entity, &GlobalTransform, &AmmoPickup)>,
) {
    let Ok((player_transform, mut pouch)) = players.single_mut() else {
        return;
    };
    let player_position = player_transform.translation();

    for (entity, transform, pickup) in &pickups {
        if transform.translation().distance(player_position) > COLLECT_RADIUS {
            continue;
        }

        pouch.add(pickup.kind, pickup.amount);
        play_sound(&mut commands, assets.load("sounds/weapon_change.ogg"));
        commands.entity(entity).despawn();
    }
}

fn expire_pickups(
    mut commands: Commands,
    time: Res<Time>,
    mut pickups: Query<(Entity, &mut AmmoPickup)>,
) {
    for (entity, mut pickup) in &mut pickups {
        if pickup.life.tick(time.delta()).is_finished() {
            commands.entity(entity).despawn();
        }
    }
}
