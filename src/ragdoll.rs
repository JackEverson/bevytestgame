//! Ragdolls: dead chasers go limp and tumble as jointed bodies.
//!
//! The trick that makes this affordable: **a skinned mesh follows bone
//! *entities*, not the bone *hierarchy*.** Skinning reads each joint's
//! `GlobalTransform` wherever that entity happens to be. So rather than
//! simulating separate proxy bodies and copying their transforms back onto the
//! skeleton every frame - through each parent's inverse, in hierarchy order,
//! against last frame's propagation - the chosen bones are *detached* from the
//! skeleton and the physics components go directly on them.
//!
//! Once a bone is a root entity, its `Transform` *is* its world transform, so
//! the solver can own it outright. The mesh deforms to follow. Bones that are
//! not simulated (neck, hands, toes) stay parented to the nearest simulated
//! bone with their pose frozen, and ride along.
//!
//! Eleven bodies: hips, torso, head, and upper/lower limbs. Nobody simulates
//! fingers.

use avian3d::prelude::*;
use bevy::ecs::hierarchy::ChildOf;
use bevy::prelude::*;
use rand::Rng;
use std::collections::HashMap;

use crate::combat::Died;
use crate::enemy::{Chaser, Corpse};
use crate::player::Player;

/// Shove away from the killer, matching the hoverers' death kick.
const KICK_SPEED: f32 = 5.0;
/// Ragdolls settle rather than bounce: flesh, not rubber.
const PART_LINEAR_DAMPING: f32 = 0.6;
const PART_ANGULAR_DAMPING: f32 = 1.2;

/// How far a joint can swing away from its rest direction, and twist about the
/// bone axis. Uniform limits are a simplification - a real knee is a hinge -
/// but at "shot zombie collapses" fidelity the difference does not read.
const SWING_LIMIT: f32 = 0.9;
const TWIST_LIMIT: f32 = 0.5;

/// One simulated body.
///
/// `length_to` measures the capsule from this bone's origin to a named child
/// (elbow to wrist, knee to ankle); bones with no measurable child (head,
/// torso) fall back to a hand-tuned length. All lengths and radii are in
/// *model* units - the bones carry the model's 0.48 scale in their transforms,
/// and Avian scales colliders by it, so world sizes come out right.
struct Part {
    bone: &'static str,
    /// Joint partner. `None` for the hips, which anchor the tree.
    parent: Option<&'static str>,
    length_to: Option<&'static str>,
    fallback_length: f32,
    radius: f32,
}

/// The character is chibi-proportioned - 3.77 model units with an outsized
/// head - so these are eyeballed against that, not against human anatomy.
const PARTS: &[Part] = &[
    Part {
        bone: "Hips",
        parent: None,
        length_to: Some("Spine"),
        fallback_length: 0.3,
        radius: 0.34,
    },
    Part {
        bone: "Spine",
        parent: Some("Hips"),
        length_to: None,
        fallback_length: 0.9,
        radius: 0.4,
    },
    Part {
        bone: "Head",
        parent: Some("Spine"),
        length_to: None,
        fallback_length: 0.7,
        radius: 0.42,
    },
    Part {
        bone: "LeftArm",
        parent: Some("Spine"),
        length_to: Some("LeftForeArm"),
        fallback_length: 0.4,
        radius: 0.13,
    },
    Part {
        bone: "LeftForeArm",
        parent: Some("LeftArm"),
        length_to: Some("LeftHand"),
        fallback_length: 0.35,
        radius: 0.11,
    },
    Part {
        bone: "RightArm",
        parent: Some("Spine"),
        length_to: Some("RightForeArm"),
        fallback_length: 0.4,
        radius: 0.13,
    },
    Part {
        bone: "RightForeArm",
        parent: Some("RightArm"),
        length_to: Some("RightHand"),
        fallback_length: 0.35,
        radius: 0.11,
    },
    Part {
        bone: "LeftUpLeg",
        parent: Some("Hips"),
        length_to: Some("LeftLeg"),
        fallback_length: 0.5,
        radius: 0.18,
    },
    Part {
        bone: "LeftLeg",
        parent: Some("LeftUpLeg"),
        length_to: Some("LeftFoot"),
        fallback_length: 0.6,
        radius: 0.15,
    },
    Part {
        bone: "RightUpLeg",
        parent: Some("Hips"),
        length_to: Some("RightLeg"),
        fallback_length: 0.5,
        radius: 0.18,
    },
    Part {
        bone: "RightLeg",
        parent: Some("RightUpLeg"),
        length_to: Some("RightFoot"),
        fallback_length: 0.6,
        radius: 0.15,
    },
];

/// Matches the corpse lifetime in `enemy.rs`: parts and joints despawn on
/// their own timers at the same moment the rest of the corpse does.
const PART_LIFETIME: f32 = 60.0;

pub struct RagdollPlugin;

impl Plugin for RagdollPlugin {
    fn build(&self, app: &mut App) {
        // The fourth independent observer of `Died`: corpse bookkeeping, hurt
        // sounds, loot and now ragdolls each react without knowing the others
        // exist.
        app.add_observer(build_ragdoll);
    }
}

#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn build_ragdoll(
    died: On<Died>,
    mut commands: Commands,
    chasers: Query<&GlobalTransform, With<Chaser>>,
    players: Query<&GlobalTransform, With<Player>>,
    children: Query<&Children>,
    names: Query<&Name>,
    globals: Query<&GlobalTransform>,
    locals: Query<&Transform>,
) {
    // Only chasers have a skeleton to break apart; hoverers keep their simpler
    // single-body corpse from `enemy.rs`.
    let Ok(corpse) = chasers.get(died.entity) else {
        return;
    };

    let bones = collect_bones(died.entity, &children, &names);

    // Flung away from the killer, like the hoverers' corpses.
    let away = players
        .single()
        .map(|p| (corpse.translation() - p.translation()).normalize_or_zero())
        .unwrap_or(Vec3::Y);
    let kick = (away + Vec3::Y * 0.6).normalize_or_zero() * KICK_SPEED;

    let mut rng = rand::rng();
    let mut spawned: HashMap<&'static str, Entity> = HashMap::new();

    for part in PARTS {
        let Some(&bone) = bones.get(part.bone) else {
            // Model not fully spawned; without a skeleton there is nothing to
            // ragdoll, and half a ragdoll is worse than none.
            continue;
        };
        let Ok(world) = globals.get(bone) else {
            continue;
        };

        // Capsule length measured from the actual rig where possible, so the
        // collider matches this model rather than an assumed one.
        let length = part
            .length_to
            .and_then(|child| bones.get(child))
            .and_then(|&c| locals.get(c).ok())
            .map(|t| t.translation.length())
            .unwrap_or(part.fallback_length);

        // Bones extend along their own +Y, with the origin at the joint. The
        // capsule is offset to cover the bone's span rather than straddling
        // the joint.
        let cylinder = (length - 2.0 * part.radius).max(0.02);
        let collider = Collider::compound(vec![(
            Vec3::Y * length * 0.5,
            Quat::IDENTITY,
            Collider::capsule(part.radius, cylinder),
        )]);

        commands.entity(bone).insert((
            // Detaching is the heart of the whole approach: as a root entity,
            // this bone's Transform is world-space and physics can own it.
            // Its former local transform is replaced by the world transform it
            // had this frame, so nothing visibly moves on the handover.
            world.compute_transform(),
            RigidBody::Dynamic,
            collider,
            LinearDamping(PART_LINEAR_DAMPING),
            AngularDamping(PART_ANGULAR_DAMPING),
            LinearVelocity(kick),
            AngularVelocity(Vec3::new(
                rng.random_range(-3.0..3.0),
                rng.random_range(-3.0..3.0),
                rng.random_range(-3.0..3.0),
            )),
            Corpse::new(PART_LIFETIME),
        ));
        commands.entity(bone).remove::<ChildOf>();

        spawned.insert(part.bone, bone);
    }

    // Joints, once every body exists. Anchors are given in world space at the
    // child bone's origin - the anatomical joint - and Avian converts them to
    // each body's local frame itself.
    for part in PARTS {
        let (Some(parent_name), Some(&child)) = (part.parent, spawned.get(part.bone)) else {
            continue;
        };
        let Some(&parent) = spawned.get(parent_name) else {
            continue;
        };
        let Ok(world) = globals.get(child) else {
            continue;
        };

        let anchor = world.translation();
        let mut joint = SphericalJoint::new(parent, child)
            .with_swing_limits(-SWING_LIMIT, SWING_LIMIT)
            .with_twist_limits(-TWIST_LIMIT, TWIST_LIMIT);
        joint.frame1 = JointFrame::global(anchor);
        joint.frame2 = JointFrame::global(anchor);

        // Joints are entities too, and get the same lifetime as the bodies
        // they connect so nothing dangles after cleanup.
        commands.spawn((Name::new("RagdollJoint"), joint, Corpse::new(PART_LIFETIME)));
    }
}

/// Maps bone names to entities under the given root.
fn collect_bones(
    root: Entity,
    children: &Query<&Children>,
    names: &Query<&Name>,
) -> HashMap<String, Entity> {
    let mut map = HashMap::new();
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if let Ok(name) = names.get(entity) {
            map.insert(name.as_str().to_string(), entity);
        }
        if let Ok(kids) = children.get(entity) {
            stack.extend(kids.iter());
        }
    }
    map
}
