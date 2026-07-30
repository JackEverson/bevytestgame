//! Character animation, with clips living in different files from the model.
//!
//! Kenney ships the mesh and each animation as separate FBX files. Merging them
//! in Blender means moving actions between armatures, which quietly produces
//! clips that report as playing and deform nothing - so the files are kept
//! separate and joined here instead.
//!
//! That works because Bevy identifies an animated bone by an
//! [`AnimationTargetId`]: a hash of the bone's *name path* from the animation
//! root. Two files exported from the same rig produce identical hashes, so a
//! clip from one binds to a skeleton from the other.
//!
//! The catch, and the reason this module is longer than it looks like it should
//! be: **Bevy's glTF loader only annotates a skeleton if that file contains
//! animations.** A model exported with no clips gets no `AnimationTargetId`s,
//! no `AnimatedBy` and no `AnimationPlayer` - the bones are ordinary entities,
//! and every clip binds to nothing without a single error anywhere. So
//! [`annotate_rig`] does the loader's job for it, applying the same naming rule.

use bevy::animation::{AnimatedBy, AnimationTargetId};
use bevy::prelude::*;
use std::time::Duration;

use crate::combat::Died;

pub const CHARACTER_MODEL: &str = "models/characters/zombie.glb";

/// Name of the node the clips were authored against. Paths are built from here
/// down, and must match the exporter's hierarchy exactly - this one string is
/// what makes cross-file clips resolve or silently fail.
const ANIMATION_ROOT: &str = "Root";

/// Clips, as `(file, index within that file)`.
///
/// The index matters as much as the file and cannot be guessed. Each export
/// carries every action present in the Blender session at the time, so
/// `idle_animation.glb` holds ten clips - five near-identical targeting poses,
/// three copies of Idle, plus a Jump and a Run. Reaching for index 0 out of
/// habit gets a static pose, which looks exactly like a broken rig.
///
/// Each clip is taken from the file named after it. `idle_animation.glb` also
/// contains a Run, but a shorter one (0.57s against 0.71s), so the copies are
/// not interchangeable and the named source is the one to trust.
const CLIP_IDLE: (&str, usize) = ("models/characters/idle_animation.glb", 5);
const CLIP_RUN: (&str, usize) = ("models/characters/run_animation.glb", 1);
const CLIP_JUMP: (&str, usize) = ("models/characters/jump_animation.glb", 6);

/// Crossfade between clips. Long enough to hide the pose change, short enough
/// that starting to walk still feels immediate.
const BLEND_TIME: Duration = Duration::from_millis(200);

/// The model is authored at roughly twice human height (3.77 units) with its
/// origin between the feet.
pub const CHARACTER_SCALE: f32 = 0.48;
/// Kenney's characters already face the way Bevy considers forward, so no
/// correction is needed. A half-turn here is what had them running at you
/// backwards.
pub const CHARACTER_FACING_OFFSET: f32 = 0.0;

pub struct CharacterAnimationPlugin;

impl Plugin for CharacterAnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, load_character_animations)
            .add_systems(Update, (annotate_rig, drive_character_action).chain())
            .add_observer(stop_on_death);
    }
}

/// The shared clip graph, built once.
#[derive(Resource)]
pub struct CharacterAnimations {
    graph: Handle<AnimationGraph>,
    idle: AnimationNodeIndex,
    run: AnimationNodeIndex,
    jump: AnimationNodeIndex,
}

/// What a character should currently look like it is doing.
///
/// Gameplay writes this; animation reads it. That indirection is what stops
/// `enemy.rs` needing to know about animation graphs, and means a second
/// animated character type needs no changes here at all.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum CharacterAction {
    Idle,
    Run,
    /// Airborne - falling, or launched. Not a deliberate jump: nothing in the
    /// game jumps on purpose yet, but a chaser walking off a ledge should not
    /// keep running through the air.
    Jump,
}

/// Marks a character whose skeleton has been wired up, so it happens once.
#[derive(Component)]
struct RigReady {
    /// The entity carrying the `AnimationPlayer`, cached so playback does not
    /// re-walk the hierarchy every frame.
    player: Entity,
}

fn load_character_animations(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let clip = |(path, index): (&str, usize)| -> Handle<AnimationClip> {
        assets.load(GltfAssetLabel::Animation(index).from_asset(path.to_string()))
    };

    // Graph node order is the order given here, unrelated to the clips' indices
    // in their source files - two sets of numbers that happen to look alike.
    let (graph, nodes) =
        AnimationGraph::from_clips([clip(CLIP_IDLE), clip(CLIP_RUN), clip(CLIP_JUMP)]);

    commands.insert_resource(CharacterAnimations {
        graph: graphs.add(graph),
        idle: nodes[0],
        run: nodes[1],
        jump: nodes[2],
    });
}

/// Characters that still need their rig annotated: they carry `CharacterAction`
/// (so they are a character at all) but not yet `RigReady`.
type UnannotatedCharacters<'w, 's> =
    Query<'w, 's, (Entity, &'static Children), (With<CharacterAction>, Without<RigReady>)>;

/// Does what the glTF loader would have done if the model file had contained
/// animations: tags every bone with its target id and gives the rig a player.
///
/// Runs every frame because glTF scenes spawn their hierarchy asynchronously -
/// the `Root` node can appear several frames after the entity owning the scene.
/// Inserting `RigReady` is what stops it happening twice.
fn annotate_rig(
    mut commands: Commands,
    animations: Res<CharacterAnimations>,
    characters: UnannotatedCharacters,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    for (character, roots) in &characters {
        let Some(rig) = find_named(ANIMATION_ROOT, roots, &children, &names) else {
            // Model has not spawned yet. Try again next frame.
            continue;
        };

        // The player lives on the animation root, which is what every target's
        // `AnimatedBy` points back at.
        commands.entity(rig).insert((
            AnimationPlayer::default(),
            AnimationGraphHandle(animations.graph.clone()),
            // Holds the current clip so switching crossfades rather than
            // snapping between poses.
            AnimationTransitions::new(),
        ));

        let mut path = Vec::new();
        annotate(&mut commands, rig, rig, &mut path, &children, &names);

        commands.entity(character).insert(RigReady { player: rig });
    }
}

/// Finds a descendant with the given name.
fn find_named(
    target: &str,
    roots: &Children,
    children: &Query<&Children>,
    names: &Query<&Name>,
) -> Option<Entity> {
    let mut stack: Vec<Entity> = roots.iter().collect();
    while let Some(entity) = stack.pop() {
        if names.get(entity).is_ok_and(|name| name.as_str() == target) {
            return Some(entity);
        }
        if let Ok(kids) = children.get(entity) {
            stack.extend(kids.iter());
        }
    }
    None
}

/// Walks the rig, giving each bone the hash of its own name path.
///
/// The path *includes* the root's own name, matching the loader: `Root` is the
/// first element, so `LeftFoot` hashes as
/// `Root/HipsCtrl/Hips/LeftUpLeg/LeftLeg/LeftFoot`. Get this off by one element
/// and every hash differs, every clip binds to nothing, and the character
/// T-poses with no error reported anywhere.
fn annotate(
    commands: &mut Commands,
    entity: Entity,
    root: Entity,
    path: &mut Vec<Name>,
    children: &Query<&Children>,
    names: &Query<&Name>,
) {
    let Ok(name) = names.get(entity) else {
        // Unnamed nodes cannot be addressed by a clip, and descending past one
        // would produce paths the exporter never generated.
        return;
    };

    path.push(name.clone());
    commands
        .entity(entity)
        .insert((AnimationTargetId::from_names(path.iter()), AnimatedBy(root)));

    if let Ok(kids) = children.get(entity) {
        for kid in kids.iter() {
            annotate(commands, kid, root, path, children, names);
        }
    }
    path.pop();
}

/// Makes each character's animation match its `CharacterAction`.
///
/// Deliberately *not* gated on `Changed<CharacterAction>`: the action is
/// usually set well before the model finishes loading, so a change-only system
/// would miss the initial state and leave the character in its bind pose.
/// Checking `is_playing_animation` instead makes this idempotent - it acts only
/// when the wrong clip is running, whenever that becomes true.
fn drive_character_action(
    animations: Res<CharacterAnimations>,
    characters: Query<(&CharacterAction, &RigReady)>,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>,
) {
    for (action, rig) in &characters {
        let node = match action {
            CharacterAction::Idle => animations.idle,
            CharacterAction::Run => animations.run,
            CharacterAction::Jump => animations.jump,
        };

        let Ok((mut player, mut transitions)) = players.get_mut(rig.player) else {
            continue;
        };

        if !player.is_playing_animation(node) {
            transitions.play(&mut player, node, BLEND_TIME).repeat();
        }
    }
}

/// Freezes a dead character's skeleton so the body can go limp.
///
/// Removing `CharacterAction` on death stops anything *changing* the clip, but
/// an `AnimationPlayer` left alone carries on playing whatever it had - which
/// is why corpses kept running on the spot while their physics body tumbled
/// underneath them. Stopping the player leaves the skeleton in its last pose
/// and hands the visible motion entirely to the rigid body.
///
/// This is also the honest limit of the effect: a real ragdoll simulates each
/// bone as its own jointed body. Here the pose is frozen and the whole
/// character tumbles as one piece.
fn stop_on_death(died: On<Died>, rigs: Query<&RigReady>, mut players: Query<&mut AnimationPlayer>) {
    let Ok(rig) = rigs.get(died.entity) else {
        return;
    };
    if let Ok(mut player) = players.get_mut(rig.player) {
        player.stop_all();
    }
}
