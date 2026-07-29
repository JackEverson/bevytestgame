//! The weapon you can see in your hands.
//!
//! Purely presentational - nothing here affects what a shot hits. The model is
//! drawn by a separate overlay camera on its own render layer, which is how
//! first-person games stop the gun poking through walls.

use avian3d::prelude::*;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;

use super::{Reloading, Weapon, WeaponHolder, WeaponInventory};
use crate::player::{Player, VIEWMODEL_LAYER, ViewmodelCamera};

/// How quickly the model catches up when the player moves. Lower feels heavier.
const SWAY_RESPONSE: f32 = 10.0;
/// Divisor applied to player velocity before it offsets the model.
const SWAY_AMOUNT: f32 = 30.0;

/// Creates the node weapon models hang from, once the overlay camera exists.
pub fn attach_holder(mut commands: Commands, cameras: Query<Entity, Added<ViewmodelCamera>>) {
    for camera in &cameras {
        commands.entity(camera).with_children(|parent| {
            parent.spawn((
                Name::new("WeaponHolder"),
                WeaponHolder,
                Transform::default(),
                Visibility::default(),
            ));
        });
    }
}

pub fn switch_weapon(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut inventories: Query<(Entity, &mut WeaponInventory)>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }

    for (entity, mut inventory) in &mut inventories {
        if inventory.slots.len() < 2 {
            continue;
        }
        inventory.current = (inventory.current + 1) % inventory.slots.len();
        inventory.dirty = true;

        // Swapping weapons abandons a reload in progress. Leaving it running
        // would finish loading the gun you are no longer holding.
        commands.entity(entity).remove::<Reloading>();
    }
}

/// Swaps the model when the equipped weapon changes.
///
/// Gated on `dirty` rather than running every frame - rebuilding a scene
/// sixty times a second would be wasteful and would restart any animation.
pub fn rebuild_viewmodel(
    mut commands: Commands,
    mut inventories: Query<&mut WeaponInventory>,
    holders: Query<(Entity, Option<&Children>), With<WeaponHolder>>,
    weapons: Res<Assets<Weapon>>,
    assets: Res<AssetServer>,
) {
    for mut inventory in &mut inventories {
        if !inventory.dirty {
            continue;
        }

        let Some(handle) = inventory.current_weapon() else {
            continue;
        };
        // The asset may not have finished loading. Leaving `dirty` set means
        // this simply retries next frame, so no explicit loading state is
        // needed for something this small.
        let Some(weapon) = weapons.get(handle) else {
            continue;
        };

        for (holder, children) in &holders {
            if let Some(children) = children {
                for child in children.iter() {
                    commands.entity(child).despawn();
                }
            }

            commands.entity(holder).with_children(|parent| {
                parent.spawn((
                    Name::new(weapon.name.clone()),
                    WorldAssetRoot(
                        assets.load(GltfAssetLabel::Scene(0).from_asset(weapon.model.clone())),
                    ),
                    Transform {
                        translation: weapon.model_offset(),
                        rotation: weapon.model_rotation(),
                        scale: Vec3::splat(weapon.model_scale),
                    },
                ));
            });
        }

        inventory.dirty = false;
    }
}

/// Puts every part of the loaded weapon model onto the viewmodel render layer.
///
/// `RenderLayers` does not propagate down a hierarchy, and glTF scenes spawn
/// their meshes asynchronously over several frames, so this walks the holder's
/// descendants each frame and tags anything new. Cheap, because it is a handful
/// of entities, and robust to whenever the scene finishes arriving.
pub fn apply_viewmodel_layer(
    mut commands: Commands,
    holders: Query<Entity, With<WeaponHolder>>,
    children: Query<&Children>,
    needs_layer: Query<(), (With<Mesh3d>, Without<RenderLayers>)>,
) {
    for holder in &holders {
        let mut stack = vec![holder];
        while let Some(entity) = stack.pop() {
            if needs_layer.get(entity).is_ok() {
                commands
                    .entity(entity)
                    .insert(RenderLayers::layer(VIEWMODEL_LAYER));
            }
            if let Ok(kids) = children.get(entity) {
                stack.extend(kids.iter());
            }
        }
    }
}

/// Lags the model behind the player's motion, so it feels like a held object
/// rather than something welded to the camera.
pub fn sway_viewmodel(
    time: Res<Time>,
    players: Query<(&LinearVelocity, &GlobalTransform), With<Player>>,
    mut holders: Query<&mut Transform, With<WeaponHolder>>,
) {
    let Ok((velocity, player_transform)) = players.single() else {
        return;
    };

    // Velocity is in world space; the offset needs to be in the player's local
    // space, or strafing would sway the gun the same way regardless of facing.
    let local_velocity = player_transform
        .affine()
        .matrix3
        .inverse()
        .mul_vec3(velocity.0);
    let target = -local_velocity / SWAY_AMOUNT;

    for mut transform in &mut holders {
        transform.translation = transform
            .translation
            .lerp(target, (SWAY_RESPONSE * time.delta_secs()).min(1.0));
    }
}
