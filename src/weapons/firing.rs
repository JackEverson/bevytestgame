//! Shooting: hitscan raycasts, recoil, impact effects.

use avian3d::prelude::*;
use bevy::prelude::*;
use rand::Rng;

use super::{MeleeSwing, Reloading, Weapon, WeaponCooldown, WeaponInventory};
use crate::audio::play_sound;
use crate::combat::{Damage, Health, HitLanded};
use crate::player::{PlayerCamera, PlayerLook};

/// How long an impact marker stays on the wall.
const IMPACT_LIFETIME: f32 = 0.15;
const IMPACT_SIZE: f32 = 0.12;

/// A short-lived mark left where a shot landed.
#[derive(Component)]
pub struct Impact(Timer);

#[allow(clippy::too_many_arguments)]
pub fn fire(
    mut commands: Commands,
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    spatial: SpatialQuery,
    weapons: Res<Assets<Weapon>>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    // `Without<Reloading>` is the entire "you cannot shoot mid-reload" rule.
    // A reloading player is simply not in this query, so there is no check to
    // forget and no flag to leave stale.
    mut players: Query<
        (
            Entity,
            &mut WeaponInventory,
            &mut WeaponCooldown,
            &mut PlayerLook,
        ),
        (Without<Reloading>, Without<MeleeSwing>),
    >,
    cameras: Query<&GlobalTransform, With<PlayerCamera>>,
    damageable: Query<(), With<Health>>,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };

    for (player, mut inventory, mut cooldown, mut look) in &mut players {
        cooldown.0.tick(time.delta());

        // Held rather than just-pressed, so a low cooldown gives automatic fire
        // and a high one gives semi-automatic. One value, two feels.
        if !mouse.pressed(MouseButton::Left) || !cooldown.0.is_finished() {
            continue;
        }

        let Some(weapon) = inventory.current_weapon().and_then(|h| weapons.get(h)) else {
            continue;
        };
        // Empty. `start_reload` picks this up in the same frame and begins the
        // reload, so running dry never needs handling here beyond stopping.
        match inventory.current_mut() {
            Some(slot) if slot.magazine > 0 => {
                // One round per trigger pull, whatever `shot_count` is: a
                // shotgun shell throws three pellets but is still one shell.
                slot.magazine -= 1;
            }
            _ => continue,
        }

        cooldown.0 = Timer::from_seconds(weapon.cooldown, TimerMode::Once);
        play_sound(&mut commands, assets.load(weapon.sound.clone()));

        let origin = camera.translation();
        // Excluding the player matters: the ray starts inside their own capsule
        // and would otherwise hit it immediately, every shot.
        let filter = SpatialQueryFilter::from_excluded_entities([player]);

        for _ in 0..weapon.shot_count {
            let direction = spread_direction(camera, weapon.spread, weapon.max_distance);

            let Some(hit) = spatial.cast_ray(
                origin,
                direction,
                weapon.max_distance,
                // `solid: true` counts a ray starting inside a shape as an
                // immediate hit, which is what you want for hitscan.
                true,
                &filter,
            ) else {
                continue;
            };

            // Anything with Health responds; anything else silently ignores it.
            // This is why firing needs no knowledge of what enemies are.
            commands.trigger(Damage {
                entity: hit.entity,
                amount: weapon.damage,
            });

            // Feedback only for hits that actually did something - a hitmarker
            // on every wall would make it worthless as a signal.
            if damageable.get(hit.entity).is_ok() {
                commands.trigger(HitLanded);
            }

            spawn_impact(
                &mut commands,
                &mut meshes,
                &mut materials,
                origin + direction * hit.distance,
                hit.normal,
            );
        }

        // Recoil. Only the camera kicks - physically shoving the body would
        // fight Tnua, which owns the character's velocity. A real knockback
        // would be a `TnuaBuiltinKnockback` action added to the control scheme.
        let kick_pitch = rand::rng().random_range(weapon.kick_min[0]..=weapon.kick_max[0]);
        let kick_yaw = rand::rng().random_range(weapon.kick_min[1]..=weapon.kick_max[1]);
        let yaw_sign = if rand::rng().random_bool(0.5) {
            1.0
        } else {
            -1.0
        };

        look.pitch = (look.pitch + kick_pitch).clamp(-1.54, 1.54);
        look.yaw += kick_yaw * yaw_sign;
    }
}

/// Scatters a shot within a cone.
///
/// Spread is expressed as lateral offset at maximum range, matching the
/// original: it means "how far off target at the far end", which is easier to
/// reason about than an angle.
fn spread_direction(camera: &GlobalTransform, spread: f32, distance: f32) -> Dir3 {
    let forward = camera.forward() * distance;

    if spread <= 0.0 {
        return Dir3::new(forward).unwrap_or(Dir3::NEG_Z);
    }

    let mut rng = rand::rng();
    let offset = camera.right() * rng.random_range(-spread..spread)
        + camera.up() * rng.random_range(-spread..spread);

    Dir3::new(forward + offset).unwrap_or(Dir3::NEG_Z)
}

fn spawn_impact(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    position: Vec3,
    normal: Vec3,
) {
    let material = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.85, 0.4),
        // Unlit and emissive so it reads as a flash rather than a sticker.
        unlit: true,
        ..default()
    });

    commands.spawn((
        Name::new("Impact"),
        Impact(Timer::from_seconds(IMPACT_LIFETIME, TimerMode::Once)),
        Mesh3d(meshes.add(Rectangle::new(IMPACT_SIZE, IMPACT_SIZE))),
        MeshMaterial3d(material),
        // Lifted very slightly off the surface, or it z-fights with the wall.
        Transform::from_translation(position + normal * 0.01).looking_to(normal, Vec3::Y),
    ));
}

pub fn tick_impacts(
    mut commands: Commands,
    time: Res<Time>,
    mut impacts: Query<(Entity, &mut Impact)>,
) {
    for (entity, mut impact) in &mut impacts {
        if impact.0.tick(time.delta()).is_finished() {
            commands.entity(entity).despawn();
        }
    }
}
