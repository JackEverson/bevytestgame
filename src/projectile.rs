//! Travelling projectiles.
//!
//! Unlike the player's hitscan weapons, these take time to arrive - which is
//! the entire point. A hitscan enemy is a damage tick you can only avoid by
//! breaking line of sight; a projectile enemy is something you play against,
//! because the shot exists in the world for a second and you can step out of it.
//!
//! Note what these deliberately are *not*: they have no `RigidBody` and no
//! `Collider`, so the physics engine never simulates them. Each frame they
//! sweep a ray along the exact path they are about to travel and move only if
//! it is clear. A simulated body moving at 12 units/second can pass clean
//! through a thin wall between two frames; a swept ray cannot miss it.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::combat::{Damage, Health};

/// How long a projectile survives before giving up. Without this, every shot
/// that misses flies away forever and the entity count only ever grows.
const PROJECTILE_LIFETIME: f32 = 5.0;
const PROJECTILE_RADIUS: f32 = 0.12;

pub struct ProjectilePlugin;

impl Plugin for ProjectilePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, init_projectile_assets)
            .add_systems(Update, move_projectiles);
    }
}

#[derive(Component)]
pub struct Projectile {
    pub velocity: Vec3,
    pub damage: f32,
    /// Who fired it. Excluded from the sweep so a shot cannot hit the thing
    /// that spawned it on its very first frame, while still being inside it.
    pub owner: Entity,
    life: Timer,
}

/// Mesh and material shared by every projectile.
///
/// Built once at startup rather than per shot: creating a material per
/// projectile would fill the asset store with thousands of identical entries
/// and defeat batching entirely.
#[derive(Resource)]
pub struct ProjectileAssets {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

fn init_projectile_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(ProjectileAssets {
        mesh: meshes.add(Sphere::new(PROJECTILE_RADIUS)),
        material: materials.add(StandardMaterial {
            // Alpha in the colour does nothing on its own - the material also
            // has to be told to use a blending alpha mode, or it renders fully
            // opaque and the alpha is silently ignored.
            base_color: Color::srgba(1.0, 0.6, 0.2, 0.65),
            alpha_mode: AlphaMode::Blend,
            // Unlit so it stays clearly visible in shadow. A projectile you
            // cannot see is not a mechanic, it is an unfair hit.
            unlit: true,
            ..default()
        }),
    });
}

pub fn spawn_projectile(
    commands: &mut Commands,
    assets: &ProjectileAssets,
    origin: Vec3,
    velocity: Vec3,
    damage: f32,
    owner: Entity,
) {
    commands.spawn((
        Name::new("Projectile"),
        Projectile {
            velocity,
            damage,
            owner,
            life: Timer::from_seconds(PROJECTILE_LIFETIME, TimerMode::Once),
        },
        Mesh3d(assets.mesh.clone()),
        MeshMaterial3d(assets.material.clone()),
        Transform::from_translation(origin),
    ));
}

fn move_projectiles(
    mut commands: Commands,
    time: Res<Time>,
    spatial: SpatialQuery,
    damageable: Query<(), With<Health>>,
    mut projectiles: Query<(Entity, &mut Projectile, &mut Transform)>,
) {
    let delta = time.delta_secs();

    for (entity, mut projectile, mut transform) in &mut projectiles {
        if projectile.life.tick(time.delta()).is_finished() {
            commands.entity(entity).despawn();
            continue;
        }

        let step = projectile.velocity * delta;
        let Ok(direction) = Dir3::new(step) else {
            continue;
        };

        let filter = SpatialQueryFilter::from_excluded_entities([projectile.owner]);

        // Sweep the frame's movement before committing to it.
        if let Some(hit) = spatial.cast_ray(
            transform.translation,
            direction,
            step.length(),
            true,
            &filter,
        ) {
            // Walls stop it just as surely as targets do; they simply take no
            // damage. Both cases end the projectile's life.
            if damageable.get(hit.entity).is_ok() {
                commands.trigger(Damage {
                    entity: hit.entity,
                    amount: projectile.damage,
                });
            }

            commands.entity(entity).despawn();
            continue;
        }

        transform.translation += step;
    }
}
