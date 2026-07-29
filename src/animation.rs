//! Character animation.
//!
//! Bevy plays animations through an `AnimationGraph` - a shared asset listing
//! every clip - plus an `AnimationPlayer` on the entity that owns the skeleton.
//! Two awkward facts shape this module:
//!
//! * The `AnimationPlayer` is not on the entity you spawn. It lives somewhere
//!   inside the glTF scene's hierarchy, and that hierarchy appears
//!   asynchronously over several frames.
//! * The clips live in the same `.glb` as the mesh, addressed by index.
//!
//! So gameplay code never touches an `AnimationPlayer`. It sets a
//! [`CharacterAction`] on the entity it spawned and this module finds the
//! player, whenever it turns up, and makes it match.

use bevy::prelude::*;
use std::time::Duration;

pub const CHARACTER_MODEL: &str = "models/characters/zombie.glb";

/// Kenney ships the mesh and each animation as separate FBX files; the
/// conversion script merges them in this order. Index rather than name because
/// `GltfAssetLabel::Animation` is positional - if the script's clip list
/// changes, these change with it.
const CLIP_IDLE: usize = 0;
const CLIP_RUN: usize = 1;
// The model also carries a jump clip at index 2. Nothing jumps yet, so it is
// left out of the graph rather than loaded and ignored - a node nothing can
// reach is dead weight in an asset that gets cloned per character.

/// Crossfade between clips. Long enough to hide the pose change, short enough
/// that starting to walk still feels immediate.
const BLEND_TIME: Duration = Duration::from_millis(200);

/// The model is authored at roughly twice human height (3.77 units) with its
/// origin between the feet.
pub const CHARACTER_SCALE: f32 = 0.48;
/// Kenney's characters face +Z, while Bevy treats -Z as forward. Without this
/// the zombie moonwalks toward you.
pub const CHARACTER_FACING_OFFSET: f32 = std::f32::consts::PI;

pub struct CharacterAnimationPlugin;

impl Plugin for CharacterAnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, load_character_animations)
            .add_systems(Update, (attach_animation_graph, drive_character_action));
    }
}

/// The shared clip graph, built once.
#[derive(Resource)]
pub struct CharacterAnimations {
    graph: Handle<AnimationGraph>,
    idle: AnimationNodeIndex,
    run: AnimationNodeIndex,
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
}

fn load_character_animations(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let clip = |index: usize| -> Handle<AnimationClip> {
        assets.load(GltfAssetLabel::Animation(index).from_asset(CHARACTER_MODEL))
    };

    let (graph, nodes) = AnimationGraph::from_clips([clip(CLIP_IDLE), clip(CLIP_RUN)]);

    commands.insert_resource(CharacterAnimations {
        graph: graphs.add(graph),
        idle: nodes[CLIP_IDLE],
        run: nodes[CLIP_RUN],
    });
}

/// Gives every newly appeared `AnimationPlayer` the shared graph.
///
/// Runs every frame rather than once, because glTF scenes spawn their
/// hierarchy asynchronously - a player can appear several frames after the
/// entity that owns the scene. `Without<AnimationGraphHandle>` makes it
/// self-limiting: once wired, an entity stops matching.
fn attach_animation_graph(
    mut commands: Commands,
    animations: Res<CharacterAnimations>,
    players: Query<Entity, (With<AnimationPlayer>, Without<AnimationGraphHandle>)>,
) {
    for entity in &players {
        commands.entity(entity).insert((
            AnimationGraphHandle(animations.graph.clone()),
            // Holds the currently-playing clip so switching can crossfade
            // rather than snapping between poses.
            AnimationTransitions::new(),
        ));
    }
}

/// Makes each character's animation match its `CharacterAction`.
///
/// Deliberately *not* gated on `Changed<CharacterAction>`: the action is
/// usually set before the model has finished loading, so a change-only system
/// would miss the initial state and leave the character frozen in its bind
/// pose. Checking `is_playing_animation` instead makes this idempotent - it
/// only acts when the wrong clip is running, whenever that becomes true.
fn drive_character_action(
    animations: Res<CharacterAnimations>,
    characters: Query<(&CharacterAction, &Children)>,
    children: Query<&Children>,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>,
) {
    for (action, roots) in &characters {
        let node = match action {
            CharacterAction::Idle => animations.idle,
            CharacterAction::Run => animations.run,
        };

        // Walk down to find the player inside the spawned scene.
        let mut stack: Vec<Entity> = roots.iter().collect();
        while let Some(entity) = stack.pop() {
            if let Ok((mut player, mut transitions)) = players.get_mut(entity) {
                if !player.is_playing_animation(node) {
                    transitions.play(&mut player, node, BLEND_TIME).repeat();
                }
                break;
            }
            if let Ok(kids) = children.get(entity) {
                stack.extend(kids.iter());
            }
        }
    }
}
