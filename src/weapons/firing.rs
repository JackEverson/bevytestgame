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

/// Not mid-reload and not mid-swing.
///
/// `Without<Reloading>` is the entire "you cannot shoot mid-reload" rule. A
/// reloading player is simply not in this query, so there is no check to
/// forget and no flag to leave stale.
type ReadyToFirePlayers<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut WeaponInventory,
        &'static mut WeaponCooldown,
        &'static mut PlayerLook,
    ),
    (Without<Reloading>, Without<MeleeSwing>),
>;

#[allow(clippy::too_many_arguments)]
pub fn fire(
    mut commands: Commands,
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    spatial: SpatialQuery,
    weapons: Res<Assets<Weapon>>,
    assets: Res<AssetServer>,
    impact_assets: Res<ImpactAssets>,
    mut players: ReadyToFirePlayers,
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
                &impact_assets,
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

/// Mesh and material shared by every impact mark.
///
/// Built once rather than per hit. A material per impact means a unique bind
/// group per impact, which cannot batch with anything - and at the repeater's
/// ten shots a second it is ten asset creations and ten destructions every
/// second for marks that live 0.15s. Same reasoning as `ProjectileAssets`.
#[derive(Resource)]
pub(super) struct ImpactAssets {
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

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// Runs the real startup system rather than hand-building an `ImpactAssets`,
    /// so this test would fail if `init_impact_assets` ever stopped actually
    /// sharing a single mesh and material. `Assets::add` needs no `AssetServer`,
    /// so a bare `World` carrying just the two asset stores is enough - no
    /// rendering or `AssetPlugin` required.
    fn init_test_world() -> (World, ImpactAssets) {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        world
            .run_system_once(init_impact_assets)
            .expect("init_impact_assets should not fail to run");
        let assets = world
            .remove_resource::<ImpactAssets>()
            .expect("init_impact_assets should have inserted ImpactAssets");
        (world, assets)
    }

    #[test]
    fn impacts_share_one_mesh_and_material() {
        // Handle equality is what makes batching possible - two impacts with
        // merely *equivalent* meshes and materials would still be separate
        // bind groups. This is exactly what a reintroduced per-impact
        // `Assets::add` would break while still looking identical on screen.
        let (mut world, assets) = init_test_world();

        {
            let mut commands = world.commands();
            spawn_impact(&mut commands, &assets, Vec3::ZERO, Vec3::Y);
            spawn_impact(&mut commands, &assets, Vec3::X, Vec3::Y);
        }
        world.flush();

        let handles: Vec<_> = world
            .query::<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>()
            .iter(&world)
            .map(|(mesh, material)| (mesh.0.clone(), material.0.clone()))
            .collect();

        assert_eq!(handles.len(), 2, "expected exactly two spawned impacts");
        assert_eq!(
            handles[0].0, handles[1].0,
            "impacts should share one mesh handle"
        );
        assert_eq!(
            handles[0].1, handles[1].1,
            "impacts should share one material handle"
        );
    }
}
