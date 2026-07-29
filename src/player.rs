//! The player: spawning, looking, moving, and dying.
//!
//! Movement is delegated to Tnua, a floating character controller. Rather than
//! resting a capsule on the ground, it holds the character a fixed height above
//! whatever it finds below via a spring. Stairs and bumps stop being special
//! cases, because a step is just a change in the measured ground distance.

use avian3d::prelude::*;
use bevy::camera::visibility::RenderLayers;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_tnua::builtins::{
    TnuaBuiltinDash, TnuaBuiltinDashConfig, TnuaBuiltinJumpConfig, TnuaBuiltinWalkConfig,
};
use bevy_tnua::prelude::*;
use bevy_tnua_avian3d::{TnuaAvian3dPlugin, TnuaAvian3dSensorShape};

use crate::atmosphere::world_fog;
use crate::audio::{play_random, play_sound};
use crate::checkpoint::Checkpoint;
use crate::combat::{Died, Health};

/// Render layer for first-person weapon models.
///
/// The held weapon is drawn by a second camera with a very short near plane, so
/// it can never clip into walls the way it would if drawn with the world. The
/// original does the same thing with a SubViewport and `layers = 2`.
pub const VIEWMODEL_LAYER: usize = 1;

/// Tuning, mirroring the original's exported properties.
const MOVE_SPEED: f32 = 15.0;
/// The original uses `jump_strength = 8` against a hand-rolled gravity of 20,
/// which peaks at 8²/(2·20) = 1.6m. Tnua expresses jumps as a height directly.
const JUMP_HEIGHT: f32 = 4.0;
const MAX_JUMPS: usize = 2;

/// Dash charges, and how long one takes to come back.
pub const MAX_DASHES: usize = 3;
const DASH_RECHARGE_SECS: f32 = 1.0;
/// How far a dash carries you. Distance rather than speed, because distance is
/// what you judge when deciding whether a gap is crossable.
const DASH_DISTANCE: f32 = 7.0;
/// The original divides mouse pixels by 700; this is the same thing expressed
/// as a multiplier, which is easier to reason about.
const LOOK_SENSITIVITY: f32 = 1.0 / 700.0;
const PLAYER_HEALTH: f32 = 100.0;

const SPAWN_POINT: Vec3 = Vec3::new(0.0, 3.0, 0.0);
/// Fall below this and you are out of the world. Without it, walking off the
/// arena means falling forever with no way back - the physics engine has no
/// opinion about a body with nothing beneath it.
const KILL_HEIGHT: f32 = -20.0;
/// Height you re-enter the world at after falling off. High enough that the
/// fall back down is long enough to register as a loop rather than a teleport.
const FALL_RESPAWN_HEIGHT: f32 = 200.0;
/// Horizontal position is clamped inside this before dropping you back in -
/// otherwise you re-enter directly above the gap you just fell through and
/// simply fall again. Half the walkway width, so you land on decking.
const CORRIDOR_SAFE_EXTENT: f32 = 4.0;

/// Capsule is 1.8m tall (0.4 radius + 1.0 body), so its centre sits 0.9 above
/// its base. `FLOAT_HEIGHT` must exceed that with room to spare - too tight a
/// margin and the float spring's overshoot drives the capsule into the ground,
/// where the physics solver fights it and the character jitters.
const CAPSULE_RADIUS: f32 = 0.4;
const CAPSULE_LENGTH: f32 = 1.0;
const FLOAT_HEIGHT: f32 = 1.3;
/// Eye position relative to the body origin, giving roughly 1.7m eye height.
const EYE_OFFSET: f32 = 0.4;

/// Vertical field of view. Bevy's `fov` is vertical while games conventionally
/// quote horizontal, so this reads narrower than the number suggests: at 16:9,
/// 75° vertical is roughly 106° horizontal. Bevy's default is 45° (~73°
/// horizontal), which is tight for a movement shooter.
const FOV_DEGREES: f32 = 75.0;
/// The viewmodel camera is deliberately kept narrower than the world camera.
/// Rendering the weapon at a wide FOV stretches it badly toward the edges.
/// It is also the lever for weapon size: *raising* this shrinks the gun,
/// because a wider view makes everything within it smaller.
const VIEWMODEL_FOV_DEGREES: f32 = 55.0;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            // All three must share a schedule or the controller runs out of
            // step with the physics solver.
            TnuaControllerPlugin::<PlayerControls>::new(PhysicsSchedule),
            TnuaAvian3dPlugin::new(PhysicsSchedule),
        ))
        .add_systems(Startup, spawn_player)
        // `apply_look` runs last so it picks up recoil written by the weapon
        // systems earlier in the frame.
        .add_systems(
            Update,
            (grab_cursor, look, respawn_if_fallen, apply_look).chain(),
        )
        // Tnua reads user intent inside this set, before it solves. Registering
        // outside it means several of its features silently stop working.
        .add_systems(PhysicsSchedule, movement.in_set(TnuaUserControlsSystems))
        .add_observer(on_player_died);
    }
}

/// The set of moves the player can perform.
///
/// The derive generates `PlayerControlsConfig` (holding a `basis` field plus one
/// per variant) and `PlayerControlsActionDiscriminant`. Adding a dash later means
/// adding one variant here and one config block below.
#[derive(TnuaScheme)]
#[scheme(basis = TnuaBuiltinWalk)]
pub enum PlayerControls {
    Jump(TnuaBuiltinJump),
    Dash(TnuaBuiltinDash),
}

#[derive(Component)]
pub struct Player;

/// Marks the world camera, so weapon code can find the ray origin without
/// caring how the player is assembled.
#[derive(Component)]
pub struct PlayerCamera;

/// Marks the overlay camera that draws the held weapon.
#[derive(Component)]
pub struct ViewmodelCamera;

/// Yaw and pitch live here rather than being read back from the Transform.
/// Decomposing a quaternion into Euler angles every frame is lossy and drifts,
/// and the body is a dynamic rigid body whose rotation we must not write to.
#[derive(Component, Default)]
pub struct PlayerLook {
    pub yaw: f32,
    pub pitch: f32,
}

/// Air-jump budget, refilled on landing.
///
/// Tnua ships a helper for this, but the current one carries trait bounds a
/// simple scheme doesn't satisfy and its predecessor is deprecated. Counting
/// jumps against `is_airborne()` is a handful of lines and behaves identically.
#[derive(Component)]
pub struct JumpState {
    remaining: usize,
    /// Whether the jump currently being held started from a valid press. Tnua
    /// wants the action fed every frame the button is down so it can vary jump
    /// height, but the budget must only be spent once per press.
    holding: bool,
    /// Previous frame's grounded state, so landing can be detected as a
    /// transition rather than polled as a condition.
    was_airborne: bool,
}

/// Dash charges and their trickle-back timer.
#[derive(Component)]
pub struct DashCharges {
    pub remaining: usize,
    recharge: Timer,
}

impl Default for DashCharges {
    fn default() -> Self {
        Self {
            remaining: MAX_DASHES,
            recharge: Timer::from_seconds(DASH_RECHARGE_SECS, TimerMode::Repeating),
        }
    }
}

impl Default for JumpState {
    fn default() -> Self {
        Self {
            remaining: MAX_JUMPS,
            holding: false,
            was_airborne: false,
        }
    }
}

fn spawn_player(mut commands: Commands, mut configs: ResMut<Assets<PlayerControlsConfig>>) {
    let config = configs.add(PlayerControlsConfig {
        basis: TnuaBuiltinWalkConfig {
            speed: MOVE_SPEED,
            float_height: FLOAT_HEIGHT,
            acceleration: 60.0,
            // Lower than ground acceleration: full air control feels floaty,
            // none at all feels unresponsive.
            air_acceleration: 20.0,
            coyote_time: 0.15,
            max_slope: 50f32.to_radians(),
            ..default()
        },
        jump: TnuaBuiltinJumpConfig {
            height: JUMP_HEIGHT,
            ..default()
        },
        dash: TnuaBuiltinDashConfig {
            speed: 30.0,
            // Bleeds off to normal walking speed at the end rather than
            // stopping dead, so a dash flows back into running.
            brake_to_speed: MOVE_SPEED,
            ..default()
        },
    });

    commands
        .spawn((
            Name::new("Player"),
            Player,
            Health::new(PLAYER_HEALTH),
            PlayerLook::default(),
            RigidBody::Dynamic,
            Collider::capsule(CAPSULE_RADIUS, CAPSULE_LENGTH),
            // Tnua can keep the body upright itself, but locking rotation is
            // cheaper and removes any chance of tipping.
            LockedAxes::ROTATION_LOCKED,
            TnuaController::<PlayerControls>::default(),
            TnuaConfig::<PlayerControls>(config),
            // A flat disc, narrower than the capsule. Flat because a rounded
            // cast surface makes the measured ground distance wobble over
            // edges; narrower so that pressing against a wall cannot be
            // mistaken for ground and launch the player upwards.
            TnuaAvian3dSensorShape(Collider::cylinder(CAPSULE_RADIUS - 0.05, 0.1)),
            JumpState::default(),
            DashCharges::default(),
            Transform::from_translation(SPAWN_POINT),
            Visibility::default(),
        ))
        .with_children(|parent| {
            parent.spawn((
                Name::new("Camera"),
                PlayerCamera,
                Camera3d::default(),
                Projection::Perspective(PerspectiveProjection {
                    fov: FOV_DEGREES.to_radians(),
                    ..default()
                }),
                // Only the world camera gets fog. Putting it on the viewmodel
                // camera too would fade the weapon in your hands.
                world_fog(),
                Transform::from_xyz(0.0, EYE_OFFSET, 0.0),
            ));

            // Second camera, drawn on top of the first, showing only the
            // viewmodel layer. `clear_color: None` keeps the world visible
            // underneath; the short near plane stops the weapon clipping.
            parent.spawn((
                Name::new("ViewmodelCamera"),
                ViewmodelCamera,
                Camera3d::default(),
                Camera {
                    order: 1,
                    clear_color: ClearColorConfig::None,
                    ..default()
                },
                Projection::Perspective(PerspectiveProjection {
                    fov: VIEWMODEL_FOV_DEGREES.to_radians(),
                    near: 0.01,
                    ..default()
                }),
                Transform::from_xyz(0.0, EYE_OFFSET, 0.0),
                RenderLayers::layer(VIEWMODEL_LAYER),
            ));
        });
}

/// Click to capture the cursor, Escape to release it.
fn grab_cursor(
    mut cursors: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    for mut cursor in &mut cursors {
        // `just_pressed` rather than writing every frame: any mutable access
        // marks the component changed, and the window system reacts to that.
        if mouse.just_pressed(MouseButton::Left) {
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
        }
        if keys.just_pressed(KeyCode::Escape) {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        }
    }
}

/// Accumulates mouse input into `PlayerLook`. Does not touch any Transform.
fn look(
    mut players: Query<&mut PlayerLook>,
    cursors: Query<&CursorOptions, With<PrimaryWindow>>,
    motion: Res<AccumulatedMouseMotion>,
) {
    let grabbed = cursors
        .iter()
        .any(|c| matches!(c.grab_mode, CursorGrabMode::Locked));
    if !grabbed || motion.delta == Vec2::ZERO {
        return;
    }

    for mut look in &mut players {
        look.yaw -= motion.delta.x * LOOK_SENSITIVITY;
        // Just short of straight up and down: at exactly ±90° the view basis
        // degenerates.
        look.pitch = (look.pitch - motion.delta.y * LOOK_SENSITIVITY).clamp(-1.54, 1.54);
    }
}

/// Writes `PlayerLook` onto the cameras.
///
/// Deliberately separate from `look`: weapon recoil also writes to `PlayerLook`,
/// and when applying the rotation lived inside the mouse handler it was skipped
/// on any frame the mouse hadn't moved. Recoil then sat unapplied until you
/// happened to move the mouse, sometimes seconds later.
///
/// `Changed<PlayerLook>` means this costs nothing on frames where neither the
/// mouse nor a weapon touched it, and picks up both sources automatically.
fn apply_look(
    players: Query<&PlayerLook, Changed<PlayerLook>>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
) {
    let Ok(look) = players.single() else {
        return;
    };

    // Both cameras are children of the body, so pitching them is enough - yaw
    // feeds the movement basis rather than the transform, since the body is a
    // dynamic rigid body we must not rotate directly.
    for mut transform in &mut cameras {
        transform.rotation = Quat::from_euler(EulerRot::YXZ, look.yaw, look.pitch, 0.0);
    }
}

fn movement(
    mut commands: Commands,
    assets: Res<AssetServer>,
    time: Res<Time>,
    mut players: Query<(
        &mut TnuaController<PlayerControls>,
        &mut JumpState,
        &mut DashCharges,
        &PlayerLook,
    )>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    for (mut controller, mut jump_state, mut dashes, look) in &mut players {
        // Grounded state comes from the controller, not from a guess. Treating
        // the not-yet-configured case as airborne is the safe default: it means
        // the very first frame cannot hand out a free jump.
        let airborne = controller.is_airborne().unwrap_or(true);

        if !airborne {
            jump_state.remaining = MAX_JUMPS;
        }

        // Landing is an edge, not a state: comparing against last frame fires
        // the sound once instead of every frame spent standing still.
        if jump_state.was_airborne && !airborne {
            play_sound(&mut commands, assets.load("sounds/land.ogg"));
        }
        jump_state.was_airborne = airborne;

        // Movement follows yaw only. Deriving it from the camera's full
        // rotation would walk the player into the floor when looking down.
        let yaw = Quat::from_rotation_y(look.yaw);
        let forward = yaw * Vec3::NEG_Z;
        let right = yaw * Vec3::X;

        let mut direction = Vec3::ZERO;
        if keys.pressed(KeyCode::KeyW) {
            direction += forward;
        }
        if keys.pressed(KeyCode::KeyS) {
            direction -= forward;
        }
        if keys.pressed(KeyCode::KeyD) {
            direction += right;
        }
        if keys.pressed(KeyCode::KeyA) {
            direction -= right;
        }

        // The basis is the character's constant mode of movement, fed every
        // frame whether or not there is input.
        controller.basis = TnuaBuiltinWalk {
            desired_motion: direction.normalize_or_zero(),
            desired_forward: None,
        };

        // Tnua infers "button released" from a frame where nothing was fed, so
        // it needs to know the control system ran at all.
        controller.initiate_action_feeding();

        // Spend one jump per press, not per frame.
        if keys.just_pressed(KeyCode::Space) && jump_state.remaining > 0 {
            jump_state.remaining -= 1;
            jump_state.holding = true;

            // Three variants picked at random. Hearing the identical sample on
            // every jump is one of the fastest ways for a game to sound cheap.
            play_random(
                &mut commands,
                &[
                    assets.load("sounds/jump_a.ogg"),
                    assets.load("sounds/jump_b.ogg"),
                    assets.load("sounds/jump_c.ogg"),
                ],
            );
        }
        if keys.just_released(KeyCode::Space) {
            jump_state.holding = false;
        }

        // Charges trickle back one at a time, and the timer only runs while
        // below maximum. Ticking it permanently would mean spending a charge at
        // full could hand it straight back if the timer happened to be nearly
        // up, which reads as the cooldown randomly not applying.
        if dashes.remaining < MAX_DASHES {
            if dashes.recharge.tick(time.delta()).just_finished() {
                dashes.remaining += 1;
            }
        } else {
            dashes.recharge.reset();
        }

        if keys.just_pressed(KeyCode::ShiftLeft) && dashes.remaining > 0 {
            // Dash where you are steering, or straight ahead when standing
            // still - a dash that refuses to fire without movement input feels
            // broken rather than deliberate.
            let dash_direction = if direction == Vec3::ZERO {
                forward
            } else {
                direction.normalize()
            };

            dashes.remaining -= 1;

            play_random(
                &mut commands,
                &[
                    assets.load("sounds/jump_a.ogg"),
                    assets.load("sounds/jump_b.ogg"),
                    assets.load("sounds/jump_c.ogg"),
                ],
            );

            controller.action(PlayerControls::Dash(TnuaBuiltinDash {
                displacement: dash_direction * DASH_DISTANCE,
                allow_in_air: true,
                ..default()
            }));
        }

        if jump_state.holding && keys.pressed(KeyCode::Space) {
            // Fed every frame the key is held: that is what lets Tnua vary jump
            // height by how long the button is down.
            controller.action(PlayerControls::Jump(TnuaBuiltinJump {
                // Always permitted, because the budget above already decided
                // whether this press was allowed to happen at all.
                allow_in_air: true,
                ..default()
            }));
        }
    }
}

/// Falling off the map drops you back in from high above rather than teleporting
/// you home, so it reads as looping around the world.
///
/// Horizontal velocity is kept deliberately - killing it would feel like
/// hitting a wall mid-air, whereas keeping it makes the whole thing continuous.
fn respawn_if_fallen(
    checkpoint: Res<Checkpoint>,
    mut players: Query<(&mut Transform, &mut LinearVelocity), With<Player>>,
) {
    for (mut transform, mut velocity) in &mut players {
        if transform.translation.y > KILL_HEIGHT {
            continue;
        }

        // Re-enter above the checkpoint's stretch of corridor rather than
        // wherever you happened to fall from. Keeping your own Z would drop you
        // straight back through the same gap; keeping your own X would drop you
        // beside the walkway rather than onto it.
        transform.translation.x = checkpoint
            .0
            .x
            .clamp(-CORRIDOR_SAFE_EXTENT, CORRIDOR_SAFE_EXTENT);
        transform.translation.z = checkpoint.0.z;
        transform.translation.y = checkpoint.0.y + FALL_RESPAWN_HEIGHT;

        // Only the fall speed is cancelled. Terminal velocity from a long drop
        // would otherwise carry through and tunnel you into the floor.
        velocity.0.y = 0.0;
    }
}

/// The original reloads the whole scene when the player dies. Returning to the
/// last banked checkpoint is the same idea without tearing down the world.
fn on_player_died(
    died: On<Died>,
    checkpoint: Res<Checkpoint>,
    mut players: Query<(&mut Transform, &mut LinearVelocity, &mut Health), With<Player>>,
) {
    let Ok((mut transform, mut velocity, mut health)) = players.get_mut(died.entity) else {
        return;
    };

    // Zeroing velocity matters as much as moving the body. A dynamic rigid body
    // keeps whatever speed it had, so a player teleported back after a long
    // fall would arrive travelling fast enough to tunnel through the floor.
    transform.translation = checkpoint.0;
    velocity.0 = Vec3::ZERO;
    health.current = health.max;
}
