//! Static scenery: the monolith, plus the shared materials and block helper
//! that the corridor sections are built from.
//!
//! The corridor itself lives in `encounter`, because *when* a section appears
//! is a pacing decision rather than a geometry one. What lives here is what is
//! simply always present.
//!
//! Lighting and sky are in `atmosphere` - they are the same for every level,
//! and the camera needs the same palette.

use avian3d::prelude::*;
use bevy::prelude::*;

pub struct LevelPlugin;

impl Plugin for LevelPlugin {
    fn build(&self, app: &mut App) {
        // `PreStartup`, because `encounter` builds its first section during
        // `Startup` and needs these materials to already exist. Systems in
        // different plugins have no ordering relative to one another.
        app.add_systems(PreStartup, init_level_materials)
            .add_systems(Startup, spawn_monolith);
    }
}

/// The structure the corridor leads toward.
///
/// Deliberately enormous and deliberately far: at this range the fog leaves
/// only a silhouette, which is the point. It is a destination and a direction
/// rather than a place you can reach - it gives walking forward a meaning
/// before any of it is explained.
const MONOLITH_POSITION: Vec3 = Vec3::new(0.0, 90.0, -300.0);
const MONOLITH_SIZE: Vec3 = Vec3::new(70.0, 260.0, 70.0);

/// Materials shared by every piece of level geometry.
///
/// Built once rather than per block: a fresh `StandardMaterial` per platform
/// would fill the asset store with identical entries and stop Bevy batching
/// the draws together.
#[derive(Resource)]
pub struct LevelMaterials {
    /// The main walkway underfoot.
    pub walkway: Handle<StandardMaterial>,
    /// Floating side platforms, lighter so they read as reachable rather than
    /// as part of the scenery.
    pub ledge: Handle<StandardMaterial>,
}

fn init_level_materials(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mut matte = |colour: Color| {
        materials.add(StandardMaterial {
            base_color: colour,
            perceptual_roughness: 1.0,
            ..default()
        })
    };

    commands.insert_resource(LevelMaterials {
        walkway: matte(Color::srgb(0.15, 0.16, 0.18)),
        ledge: matte(Color::srgb(0.22, 0.21, 0.25)),
    });
}

fn spawn_monolith(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Near-black. A lit monolith catches the sun and reads as an object; a dark
    // one reads as an absence, which is considerably more unsettling at scale.
    let material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.045, 0.04, 0.055),
        perceptual_roughness: 1.0,
        ..default()
    });

    commands.spawn((
        Name::new("Monolith"),
        Mesh3d(meshes.add(Cuboid::new(
            MONOLITH_SIZE.x,
            MONOLITH_SIZE.y,
            MONOLITH_SIZE.z,
        ))),
        MeshMaterial3d(material),
        Transform::from_translation(MONOLITH_POSITION),
        // No collider: nothing can reach it, and collision geometry that far
        // out is simulation cost for something that exists to be looked at.
    ));
}

/// One static box, mesh and collider built from the same dimensions.
///
/// Deriving both from one `size` is deliberate: a collider that silently
/// disagrees with its mesh is among the most confusing bugs in a 3D game,
/// because everything looks right and nothing behaves right.
pub fn spawn_block(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    centre: Vec3,
    size: Vec3,
    name: &str,
) -> Entity {
    commands
        .spawn((
            Name::new(name.to_string()),
            // Avian takes full extents, exactly matching `Cuboid::new`.
            Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
            MeshMaterial3d(material),
            Transform::from_translation(centre),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
        ))
        .id()
}
