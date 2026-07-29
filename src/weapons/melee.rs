//! A short-range attack, always available regardless of what you are holding.
//!
//! Not a weapon in the inventory: it has no ammo, no model, and no slot. That
//! is a design choice as much as a technical one - a melee you can always reach
//! for is an answer to being cornered, whereas one that occupies a weapon slot
//! is just a bad gun.
//!
//! Modelled as a *swing state* rather than an instant. `MeleeSwing` is present
//! for the duration of the animation, damage lands partway through, and firing
//! queries `Without<MeleeSwing>`. The delay before contact is what makes it
//! feel like a swing instead of a second hitscan weapon.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::Reloading;
use crate::audio::play_sound;
use crate::combat::{Damage, Health, HitLanded};
use crate::player::{Player, PlayerCamera};

const MELEE_DAMAGE: f32 = 55.0;
/// Total length of the swing. Firing is locked out for all of it, so this is
/// the real cost of using melee.
const SWING_TIME: f32 = 0.45;
/// When during the swing the damage lands. Early enough to feel responsive,
/// late enough that the commitment is real.
const CONTACT_TIME: f32 = 0.15;
/// How far in front of the eye the hit sphere sits, and how big it is.
/// Generous: melee that misses because you were a handspan off is infuriating.
const REACH: f32 = 1.8;
const SWING_RADIUS: f32 = 1.0;

/// Present while a swing is in progress.
#[derive(Component)]
pub struct MeleeSwing {
    timer: Timer,
    /// Damage lands once per swing. Without this the contact test would run on
    /// every frame after the contact point, hitting several times per swing.
    landed: bool,
}

/// Starts a swing. Not available mid-swing or mid-reload.
pub fn start_melee(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    assets: Res<AssetServer>,
    players: Query<Entity, (With<Player>, Without<MeleeSwing>, Without<Reloading>)>,
) {
    if !keys.just_pressed(KeyCode::KeyV) {
        return;
    }

    for player in &players {
        commands.entity(player).insert(MeleeSwing {
            timer: Timer::from_seconds(SWING_TIME, TimerMode::Once),
            landed: false,
        });
        play_sound(&mut commands, assets.load("sounds/weapon_change.ogg"));
    }
}

/// Advances the swing, applies damage at the contact point, ends it when done.
pub fn resolve_melee(
    mut commands: Commands,
    time: Res<Time>,
    spatial: SpatialQuery,
    damageable: Query<(), With<Health>>,
    mut players: Query<(Entity, &mut MeleeSwing), With<Player>>,
    cameras: Query<&GlobalTransform, With<PlayerCamera>>,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };

    for (player, mut swing) in &mut players {
        swing.timer.tick(time.delta());

        if swing.timer.is_finished() {
            // Removing the component both ends the swing and re-enables
            // firing, since that query is `Without<MeleeSwing>`.
            commands.entity(player).remove::<MeleeSwing>();
            continue;
        }

        if swing.landed || swing.timer.elapsed_secs() < CONTACT_TIME {
            continue;
        }
        swing.landed = true;

        // A sphere in front of the eye rather than a ray: melee should catch
        // anything in the arc, not require a centred crosshair. Overlap rather
        // than a cast, because at this range the swing either reaches or does
        // not - there is no travel to sweep.
        let centre = camera.translation() + camera.forward() * REACH;
        let hits = spatial.shape_intersections(
            &Collider::sphere(SWING_RADIUS),
            centre,
            Quat::IDENTITY,
            &SpatialQueryFilter::from_excluded_entities([player]),
        );

        for hit in hits {
            if damageable.get(hit).is_err() {
                continue;
            }
            commands.trigger(Damage {
                entity: hit,
                amount: MELEE_DAMAGE,
            });
            commands.trigger(HitLanded);
        }
    }
}

/// How far the weapon pulls back and to the right before the strike, and where
/// it ends up after following through to the left.
const WINDUP_OFFSET: Vec3 = Vec3::new(0.28, -0.04, 0.18);
const FOLLOW_OFFSET: Vec3 = Vec3::new(-0.34, -0.14, -0.06);
/// Duration of the sweep itself, from windup pose to follow-through. Short:
/// the strike is the fast part, and everything either side of it is slower.
const SWEEP_TIME: f32 = 0.12;
/// How quickly the holder's rotation returns to rest once a swing ends.
const SETTLE_RATE: f32 = 12.0;

/// Swings the held weapon right-to-left across the view.
///
/// Runs *after* the sway system and writes the transform absolutely rather than
/// nudging it. Sway lerps the holder toward a target every frame, so a relative
/// offset would be pulled straight back out again; taking the transform over
/// completely for the duration of the swing is what makes it hold.
pub fn swing_viewmodel(
    time: Res<Time>,
    swings: Query<&MeleeSwing, With<Player>>,
    mut holders: Query<&mut Transform, With<super::WeaponHolder>>,
) {
    let Some(swing) = swings.iter().next() else {
        // Sway only ever writes translation, so without this the holder keeps
        // whatever rotation the final frame of the last swing left on it.
        let settle = (SETTLE_RATE * time.delta_secs()).min(1.0);
        for mut transform in &mut holders {
            transform.rotation = transform.rotation.slerp(Quat::IDENTITY, settle);
        }
        return;
    };

    let (translation, rotation) = swing_pose(swing.timer.elapsed_secs());
    for mut transform in &mut holders {
        transform.translation = translation;
        transform.rotation = rotation;
    }
}

/// Where the weapon sits at a given point through the swing.
///
/// Three phases, and the timings are shared with the damage: the strike lands
/// exactly as the sweep begins, so what you see and what the game does are the
/// same event rather than two things that happen to coincide.
fn swing_pose(elapsed: f32) -> (Vec3, Quat) {
    // Yaw carries the sweep: negative points the muzzle right, positive left.
    let windup_rotation = Quat::from_euler(EulerRot::YXZ, -0.5, 0.15, 0.55);
    let follow_rotation = Quat::from_euler(EulerRot::YXZ, 0.7, -0.1, -0.8);

    if elapsed < CONTACT_TIME {
        // Wind up: drift right and back, easing out so it is settled and still
        // for an instant before the strike. That pause is what sells the snap.
        let t = ease_out(elapsed / CONTACT_TIME);
        (
            Vec3::ZERO.lerp(WINDUP_OFFSET, t),
            Quat::IDENTITY.slerp(windup_rotation, t),
        )
    } else if elapsed < CONTACT_TIME + SWEEP_TIME {
        // The strike. Deliberately linear - easing here would soften the one
        // moment that should feel abrupt.
        let t = (elapsed - CONTACT_TIME) / SWEEP_TIME;
        (
            WINDUP_OFFSET.lerp(FOLLOW_OFFSET, t),
            windup_rotation.slerp(follow_rotation, t),
        )
    } else {
        // Recovery, eased so the weapon settles back rather than snapping.
        let span = (SWING_TIME - CONTACT_TIME - SWEEP_TIME).max(0.001);
        let t = ease_out(((elapsed - CONTACT_TIME - SWEEP_TIME) / span).clamp(0.0, 1.0));
        (
            FOLLOW_OFFSET.lerp(Vec3::ZERO, t),
            follow_rotation.slerp(Quat::IDENTITY, t),
        )
    }
}

/// Fast at first, slowing toward the end.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}
