//! Enemies: a hovering shooter and a ground-bound chaser.
//!
//! Two types, and the way they are modelled is the point. `Enemy` is a bare
//! marker - it says "this counts as an enemy" and nothing more, which is all
//! combat, waves and loot ever need to know. *Behaviour* lives in separate
//! components: `Hoverer` for the flyer, `Chaser` for the melee type. Systems
//! query by behaviour, so adding a third kind means adding a component and a
//! system, not another branch inside an existing one.
//!
//! Every behaviour system also requires `With<Enemy>`. That is deliberate:
//! removing `Enemy` on death switches off every behaviour at once, so the
//! corpse code did not need a single change when a second type appeared.

use avian3d::prelude::*;
use bevy::prelude::*;
use rand::Rng;
use std::f32::consts::PI;
use std::time::Duration;

use crate::animation::{
    CHARACTER_FACING_OFFSET, CHARACTER_MODEL, CHARACTER_SCALE, CharacterAction,
};
use crate::audio::play_sound;
use crate::combat::{Damage, Died, Health};
use crate::player::Player;
use crate::projectile::{ProjectileAssets, spawn_projectile};

const ENEMY_HEALTH: f32 = 100.0;
const ENEMY_DAMAGE: f32 = 5.0;
/// Slow enough to see coming and step out of. This is the number that decides
/// whether the enemies are dodgeable, so it matters more than their damage.
const PROJECTILE_SPEED: f32 = 12.0;
/// Spawn offset along the firing direction, so the shot starts outside the
/// enemy's own collider rather than inside it.
const MUZZLE_OFFSET: f32 = 0.8;
const ATTACK_INTERVAL: f32 = 0.10;
/// Deliberately shorter than the arena is long. At 30 every enemy could see
/// the player from the spawn point, so the game opened with three of them
/// already firing - engagement has to be something you choose to walk into.
const ATTACK_RANGE: f32 = 12.0;
/// Vertical bob, matching the original's `cos(time * 5)`.
const BOB_SPEED: f32 = 5.0;
const BOB_HEIGHT: f32 = 0.2;

/// The chaser: weaker than the flyer because closing the distance already
/// costs it something, and it is dangerous once it arrives.
const CHASER_HEALTH: f32 = 60.0;
const CHASER_DAMAGE: f32 = 12.0;
/// Slower than the player's run, so backing off always works. A chaser you
/// cannot outrun is a timer, not an enemy.
const CHASER_SPEED: f32 = 8.0;
/// Notices you from further away than the flyer shoots from - it needs the
/// extra distance to be worth starting the walk.
const CHASER_AGGRO_RANGE: f32 = 22.0;
const CHASER_STRIKE_RANGE: f32 = 2.6;
const CHASER_ATTACK_INTERVAL: f32 = 1.2;
/// Vertical speed above which a chaser counts as airborne. A chaser resting on
/// solid ground sits near zero, so this cleanly separates standing from falling
/// without needing a ground sensor.
const CHASER_AIRBORNE_SPEED: f32 = 2.0;

/// How hard a corpse is flung away from whoever killed it, and how fast it
/// tumbles. Enough to make death read as an impact rather than a disappearance.
const DEATH_KICK_SPEED: f32 = 7.0;
const DEATH_SPIN: f32 = 9.0;
/// Corpses persist so you can shove them around, but not forever - with
/// respawning enemies they would otherwise accumulate without limit.
const CORPSE_LIFETIME: f32 = 60.0;
/// Below this, an enemy or corpse has left the world and is removed.
const ENEMY_KILL_HEIGHT: f32 = -40.0;

pub struct EnemyPlugin;

impl Plugin for EnemyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                hover_and_aim,
                hoverer_attack,
                chase_and_strike,
                tick_corpses,
                cull_fallen,
            ),
        )
        .add_observer(on_enemy_damaged)
        .add_observer(on_enemy_died);
    }
}

/// "This is an enemy." Nothing more.
///
/// Combat, waves and loot all key off this and never ask what *kind* of enemy
/// it is - which is why adding the chaser touched none of them.
#[derive(Component)]
pub struct Enemy;

/// Behaviour: holds its post, bobs, tracks and shoots.
#[derive(Component)]
pub struct Hoverer {
    /// Where it hovers around. Stored because the bob overwrites translation
    /// every frame, so the resting position cannot be read back from it.
    home: Vec3,
    attack_timer: Timer,
}

/// Behaviour: closes the distance and hits you.
#[derive(Component)]
pub struct Chaser {
    attack_timer: Timer,
}

#[derive(Clone, Copy)]
pub enum EnemyKind {
    Hoverer,
    Chaser,
}

/// Capsule dimensions for the chaser, kept next to the model offset below
/// because the two have to agree.
const CHASER_RADIUS: f32 = 0.4;
const CHASER_CAPSULE_LENGTH: f32 = 1.0;

/// Spawns one enemy of the given kind.
///
/// Returns the entity so callers can attach their own markers - wave
/// membership, a scripted-encounter tag - without this function needing to know
/// those concepts exist.
pub fn spawn_enemy(
    commands: &mut Commands,
    assets: &AssetServer,
    kind: EnemyKind,
    position: Vec3,
) -> Entity {
    let mut entity = commands.spawn((
        Enemy,
        Transform::from_translation(position),
        Visibility::default(),
    ));

    match kind {
        EnemyKind::Hoverer => {
            entity.insert((
                Name::new("Hoverer"),
                Hoverer {
                    home: position,
                    // Identical interval for every hoverer, but each starts at a
                    // different point in it, so a row of them does not fire in
                    // lockstep.
                    attack_timer: {
                        let mut timer =
                            Timer::from_seconds(ATTACK_INTERVAL, TimerMode::Repeating);
                        timer.set_elapsed(stagger_phase(&mut rand::rng(), ATTACK_INTERVAL));
                        timer
                    },
                },
                Health::new(ENEMY_HEALTH),
                WorldAssetRoot(
                    assets.load(GltfAssetLabel::Scene(0).from_asset("models/enemy-flying.glb")),
                ),
                // Kinematic, not static: it holds its position by script rather than
                // by simulation, and a body that moves every frame must say so. This is
                // a performance rule, not a correctness one - Avian's `transform_to_position`
                // sync writes to `Position` with no `RigidBody` filter, so a `Static` body
                // whose `Transform` is overwritten every frame would still collide
                // correctly. What it would break is the static collider tree's broad-phase
                // optimiser, which assumes a static leaf's `moved_ratio` stays at 0.0 and
                // skips re-sorting work on that assumption; forcing a "static" leaf to move
                // every frame defeats it and makes the tree pay to re-check what it was
                // built to treat as settled.
                RigidBody::Kinematic,
                Collider::sphere(0.6),
            ));
        }
        EnemyKind::Chaser => {
            entity.insert((
                Name::new("Chaser"),
                Chaser {
                    attack_timer: Timer::from_seconds(CHASER_ATTACK_INTERVAL, TimerMode::Repeating),
                },
                Health::new(CHASER_HEALTH),
                // Animation reads this; nothing here knows how it is played.
                CharacterAction::Idle,
                // Dynamic, unlike the hoverer: it walks, so gravity should hold
                // it down and walls should stop it. Steering is done by writing
                // horizontal velocity and letting the solver handle the rest.
                RigidBody::Dynamic,
                Collider::capsule(CHASER_RADIUS, CHASER_CAPSULE_LENGTH),
                // Or it topples the first time it bumps into anything.
                LockedAxes::ROTATION_LOCKED,
                LinearDamping(0.5),
            ));

            // The model hangs off the body rather than being on it. The capsule's
            // origin is its centre, but the model's origin is between its feet,
            // so the child is dropped by half the capsule's height to line them up.
            entity.with_children(|parent| {
                parent.spawn((
                    Name::new("ChaserModel"),
                    WorldAssetRoot(
                        assets.load(GltfAssetLabel::Scene(0).from_asset(CHARACTER_MODEL)),
                    ),
                    Transform::from_xyz(0.0, -(CHASER_RADIUS + CHASER_CAPSULE_LENGTH * 0.5), 0.0)
                        .with_rotation(Quat::from_rotation_y(CHARACTER_FACING_OFFSET))
                        .with_scale(Vec3::splat(CHARACTER_SCALE)),
                ));
            });
        }
    };

    entity.id()
}

/// A random starting point within one attack interval.
///
/// Staggering is done by *phase*, not by interval. Varying the interval - which
/// is what the position-based version did - makes some hoverers permanently
/// slower than others and lets them drift back into sync. Offsetting where each
/// one starts within an identical interval keeps the fire rate uniform and the
/// timing spread permanently.
fn stagger_phase(rng: &mut impl Rng, interval: f32) -> Duration {
    Duration::from_secs_f32(rng.random_range(0.0..interval))
}

fn hover_and_aim(
    time: Res<Time>,
    players: Query<&GlobalTransform, With<Player>>,
    // `With<Enemy>` as well as `&Hoverer`: a dead hoverer keeps its behaviour
    // component but loses `Enemy`, and that is what stops this overwriting the
    // physics simulation the corpse is now running on.
    mut enemies: Query<(&Hoverer, &mut Transform), With<Enemy>>,
) {
    let Ok(player) = players.single() else {
        return;
    };

    for (enemy, mut transform) in &mut enemies {
        let bob = (time.elapsed_secs() * BOB_SPEED).cos() * BOB_HEIGHT;
        transform.translation = enemy.home + Vec3::Y * bob;

        // Aim slightly above the player's origin, at roughly chest height.
        let target = player.translation() + Vec3::Y * 0.5;
        transform.look_at(target, Vec3::Y);

        // The model is authored facing +Z, but `look_at` points -Z at the
        // target, so without this it tracks the player backwards. The Godot
        // original hides the same correction behind `look_at`'s
        // `use_model_front` argument.
        transform.rotate_local_y(PI);
    }
}

fn hoverer_attack(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    spatial: SpatialQuery,
    projectile_assets: Res<ProjectileAssets>,
    mut enemies: Query<(Entity, &mut Hoverer, &GlobalTransform), With<Enemy>>,
    players: Query<(Entity, &GlobalTransform), With<Player>>,
) {
    let Ok((player_entity, player_transform)) = players.single() else {
        return;
    };

    for (enemy_entity, mut enemy, transform) in &mut enemies {
        let origin = transform.translation();
        let to_player = player_transform.translation() + Vec3::Y * 0.5 - origin;
        let distance = to_player.length();

        // Range is checked before the timer ticks, so an enemy that has not
        // seen you is not quietly counting down. Walking into range gives you
        // a full interval before the first shot rather than an instant hit.
        if distance > ATTACK_RANGE {
            enemy.attack_timer.reset();
            continue;
        }

        if !enemy.attack_timer.tick(time.delta()).just_finished() {
            continue;
        }

        let Ok(direction) = Dir3::new(to_player) else {
            continue;
        };

        // Line of sight, checked before firing rather than left to the
        // projectile. Without it enemies would happily launch shots into the
        // wall in front of them whenever you were roughly nearby.
        let filter = SpatialQueryFilter::from_excluded_entities([enemy_entity]);
        let Some(hit) = spatial.cast_ray(origin, direction, distance, true, &filter) else {
            continue;
        };

        if hit.entity != player_entity {
            continue;
        }

        // Aimed at where you are *now*, with no leading. That is what makes the
        // shot dodgeable: by the time it arrives you can have moved.
        spawn_projectile(
            &mut commands,
            &projectile_assets,
            origin + direction * MUZZLE_OFFSET,
            direction * PROJECTILE_SPEED,
            ENEMY_DAMAGE,
            enemy_entity,
        );

        play_sound(&mut commands, assets.load("sounds/enemy_attack.ogg"));
    }
}

/// Walks at the player once it notices them, and hits them in reach.
///
/// Steering is a straight line with no pathfinding: it will press into a wall
/// rather than go around one. That is a real limitation, not an oversight -
/// proper navigation means a navmesh, and this arena is open enough that the
/// difference rarely shows. It is the first thing to replace if the levels
/// gain corridors.
fn chase_and_strike(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    mut enemies: Query<
        (
            &mut Chaser,
            &GlobalTransform,
            &mut Transform,
            &mut LinearVelocity,
            &mut CharacterAction,
        ),
        With<Enemy>,
    >,
    players: Query<(Entity, &GlobalTransform), With<Player>>,
) {
    let Ok((player_entity, player_transform)) = players.single() else {
        return;
    };

    for (mut chaser, global, mut transform, mut velocity, mut action) in &mut enemies {
        let to_player = player_transform.translation() - global.translation();
        // Steering is horizontal - driving toward a player on a ledge above
        // would otherwise push the chaser into the ground trying to climb.
        let flat = Vec3::new(to_player.x, 0.0, to_player.z);
        let distance = flat.length();
        // Ranges, though, are measured in three dimensions. Using the flat
        // distance for those let a chaser that had fallen off the walkway carry
        // on attacking from forty units below, because horizontally it was
        // still standing right next to you.
        let real_distance = to_player.length();

        // Airborne overrides everything else. A chaser that has walked off a
        // ledge or been shoved should not keep running on the spot in mid-air.
        // No ground sensor needed: a chaser standing on anything has almost no
        // vertical velocity, so the threshold alone separates the two cases.
        // Airborne overrides whatever the chase logic below would have chosen.
        // No ground sensor needed: a chaser standing on anything has almost no
        // vertical velocity, so the threshold alone separates the two cases.
        //
        // Expressed as a filter rather than an early branch because the chase
        // logic has several exits, and an airborne check at only one of them
        // would be overwritten by the others.
        let airborne = velocity.0.y.abs() > CHASER_AIRBORNE_SPEED;
        let pose = |grounded: CharacterAction| {
            if airborne {
                CharacterAction::Jump
            } else {
                grounded
            }
        };

        if real_distance > CHASER_AGGRO_RANGE {
            // Idle. Only horizontal velocity is cleared - zeroing Y would
            // cancel gravity and leave it hanging in the air.
            velocity.0.x = 0.0;
            velocity.0.z = 0.0;
            chaser.attack_timer.reset();
            set_action(&mut action, pose(CharacterAction::Idle));
            continue;
        }

        // Face the player. Rotation is locked in the physics engine, so writing
        // it here sticks - the solver will not fight or overwrite it.
        if distance > 0.01 {
            transform.rotation = Quat::from_rotation_y(flat.x.atan2(flat.z));
        }

        if real_distance > CHASER_STRIKE_RANGE {
            // Guard against dividing by a zero-length flat vector when the
            // player is directly overhead.
            if distance < 0.01 {
                velocity.0.x = 0.0;
                velocity.0.z = 0.0;
                set_action(&mut action, pose(CharacterAction::Idle));
                continue;
            }
            let direction = flat / distance;
            velocity.0.x = direction.x * CHASER_SPEED;
            velocity.0.z = direction.z * CHASER_SPEED;
            // Reset while closing, so arriving in reach always gives the player
            // a full interval before the first swing lands.
            chaser.attack_timer.reset();
            set_action(&mut action, pose(CharacterAction::Run));
            continue;
        }

        // In reach: stop and swing.
        velocity.0.x = 0.0;
        velocity.0.z = 0.0;
        set_action(&mut action, pose(CharacterAction::Idle));

        if chaser.attack_timer.tick(time.delta()).just_finished() {
            commands.trigger(Damage {
                entity: player_entity,
                amount: CHASER_DAMAGE,
            });
            play_sound(&mut commands, assets.load("sounds/enemy_attack.ogg"));
        }
    }
}

/// Anything that should be removed when it leaves the world: live enemies and
/// the corpses and ragdoll parts they leave behind.
type FallenQuery<'w, 's> =
    Query<'w, 's, (Entity, &'static GlobalTransform), Or<(With<Enemy>, With<Corpse>)>>;

/// Anything that falls out of the world is removed.
///
/// The obvious reason is tidiness - a chaser that walked off an edge otherwise
/// falls forever, and corpses kicked off the walkway stay in the simulation
/// until their lifetime expires.
///
/// The important reason is that a live enemy below the level keeps its
/// `WaveMember`, so the wave can never clear and the next section never rises.
/// A corridor makes that far likelier than an enclosed arena did.
fn cull_fallen(mut commands: Commands, fallen: FallenQuery) {
    for (entity, transform) in &fallen {
        if transform.translation().y < ENEMY_KILL_HEIGHT {
            commands.entity(entity).despawn();
        }
    }
}

/// Writes an action only when it actually differs.
///
/// `Mut` marks a component changed on any deref, so assigning the same value
/// every frame would flag it as changed sixty times a second and defeat any
/// `Changed<T>` filter downstream.
fn set_action(current: &mut Mut<CharacterAction>, wanted: CharacterAction) {
    if **current != wanted {
        **current = wanted;
    }
}

/// Audible confirmation that a shot connected.
///
/// This lives here rather than in the weapon code because the *enemy* decides
/// what being hit sounds like. A different enemy type would sound different
/// without firing.rs changing at all.
fn on_enemy_damaged(
    damage: On<Damage>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    enemies: Query<(), With<Enemy>>,
) {
    if enemies.get(damage.entity).is_err() {
        return;
    }
    play_sound(&mut commands, assets.load("sounds/enemy_hurt.ogg"));
}

/// A dead enemy, handed over to the physics engine.
#[derive(Component)]
pub struct Corpse(Timer);

impl Corpse {
    /// Public so `ragdoll.rs` can give detached bones and joints the same
    /// lifetime as the rest of the corpse.
    pub fn new(seconds: f32) -> Self {
        Self(Timer::from_seconds(seconds, TimerMode::Once))
    }
}

/// Turns a dead enemy into a physics object rather than deleting it.
///
/// This is not a ragdoll - a ragdoll is a jointed skeleton of bodies simulating
/// a limp figure, which needs a rigged model to be worth anything. For a cube,
/// switching the body from `Static` to `Dynamic` gets you everything you'd want
/// from one: it falls, tumbles, settles, and can be shoved around.
///
/// Three things have to happen together, and missing any one of them breaks it:
///
/// * `Enemy` is removed, or `hover_and_aim` keeps writing its Transform every
///   frame and the physics simulation is overwritten before it can be seen.
/// * `Health` is removed, so a corpse is no longer a valid target - otherwise
///   shooting it would keep producing hitmarkers.
/// * The body becomes `Dynamic`, which is what hands control to the solver.
fn on_enemy_died(
    died: On<Died>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    enemies: Query<&GlobalTransform, With<Enemy>>,
    chasers: Query<(), With<Chaser>>,
    players: Query<&GlobalTransform, With<Player>>,
) {
    let Ok(corpse) = enemies.get(died.entity) else {
        return;
    };

    play_sound(&mut commands, assets.load("sounds/enemy_destroy.ogg"));

    // Chasers ragdoll instead. `ragdoll.rs` observes the same event and takes
    // the skeleton apart; all this observer does for them is retire the live
    // enemy - including its walking capsule, which would otherwise keep
    // colliding as an invisible pillar amongst the tumbling bones.
    if chasers.get(died.entity).is_ok() {
        commands
            .entity(died.entity)
            .remove::<Enemy>()
            .remove::<Health>()
            .remove::<CharacterAction>()
            .remove::<LockedAxes>()
            .remove::<RigidBody>()
            .remove::<Collider>()
            .insert(Corpse::new(CORPSE_LIFETIME));
        return;
    }

    // Flung away from whoever shot it, with some lift so it arcs rather than
    // skidding along the floor. Falls back to straight up if there is no
    // player, so a corpse never ends up with a zero-length direction.
    let away = players
        .single()
        .map(|player| (corpse.translation() - player.translation()).normalize_or_zero())
        .unwrap_or(Vec3::Y);
    let kick = (away + Vec3::Y * 0.7).normalize_or_zero() * DEATH_KICK_SPEED;

    let mut rng = rand::rng();
    let spin = Vec3::new(
        rng.random_range(-1.0..1.0),
        rng.random_range(-1.0..1.0),
        rng.random_range(-1.0..1.0),
    )
    .normalize_or_zero()
        * DEATH_SPIN;

    commands
        .entity(died.entity)
        .remove::<Enemy>()
        .remove::<Health>()
        // Chasers spawn with rotation locked so they cannot topple while
        // walking. Leaving it locked on death means the corpse physically
        // cannot tumble - it slides and rolls flat along the ground instead of
        // falling over, which is what "it doesn't ragdoll" looks like.
        .remove::<LockedAxes>()
        // Nothing left to animate, and leaving it would keep the idle clip
        // playing on a body that is supposed to be limp.
        .remove::<CharacterAction>()
        .insert((
            Corpse::new(CORPSE_LIFETIME),
            RigidBody::Dynamic,
            // Without damping a sphere collider rolls essentially forever.
            // Mass is left to Avian, derived from the collider.
            LinearDamping(0.4),
            AngularDamping(0.7),
            // Velocity is set directly rather than as an impulse: Avian 0.7
            // replaced `ExternalImpulse` with a different forces API, and for a
            // one-off death kick the result is identical anyway.
            LinearVelocity(kick),
            AngularVelocity(spin),
        ));
}

fn tick_corpses(
    mut commands: Commands,
    time: Res<Time>,
    mut corpses: Query<(Entity, &mut Corpse)>,
) {
    for (entity, mut corpse) in &mut corpses {
        if corpse.0.tick(time.delta()).is_finished() {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::AssetPlugin;
    use bevy::world_serialization::WorldSerializationPlugin;

    /// The authored x positions of every hoverer in the corridor.
    const AUTHORED_X: [f32; 6] = [-9.0, 9.0, -11.0, 11.0, -12.0, 12.0];

    #[test]
    fn the_old_position_based_stagger_was_always_zero() {
        // Documents the bug this replaced: every authored hoverer sat at a
        // whole-numbered x, so the modulo produced no offset at all and they
        // fired in perfect lockstep.
        for x in AUTHORED_X {
            assert_eq!((x.abs() % 1.0) * 0.5, 0.0);
        }
    }

    #[test]
    fn stagger_phase_spreads_hoverers_across_the_interval() {
        let mut rng = rand::rng();
        let phases: Vec<f32> = (0..AUTHORED_X.len())
            .map(|_| stagger_phase(&mut rng, ATTACK_INTERVAL).as_secs_f32())
            .collect();

        // Every phase lands inside one interval...
        for phase in &phases {
            assert!(
                (0.0..ATTACK_INTERVAL).contains(phase),
                "phase {phase} outside [0, {ATTACK_INTERVAL})"
            );
        }

        // ...and they are not all the same value, which was the actual bug.
        let first = phases[0];
        assert!(
            phases.iter().any(|p| (p - first).abs() > f32::EPSILON),
            "all phases identical: {phases:?}"
        );
    }

    /// Spawns hoverers through the real `spawn_enemy` arm rather than calling
    /// `stagger_phase` directly - `stagger_phase` being correct in isolation
    /// says nothing about whether the spawn site actually uses it.
    fn spawn_hoverers(positions: &[f32]) -> (App, Vec<Entity>) {
        let mut app = crate::test_support::test_app();
        app.add_plugins((AssetPlugin::default(), WorldSerializationPlugin));

        let world = app.world_mut();
        let assets = world.resource::<AssetServer>().clone();
        let entities = {
            let mut commands = world.commands();
            positions
                .iter()
                .map(|&x| {
                    spawn_enemy(
                        &mut commands,
                        &assets,
                        EnemyKind::Hoverer,
                        Vec3::new(x, 0.0, 0.0),
                    )
                })
                .collect::<Vec<_>>()
        };
        world.flush();

        (app, entities)
    }

    #[test]
    fn hoverers_spawned_at_the_same_x_get_different_phases() {
        // The exact case the old code got wrong: `(x.abs() % 1.0) * 0.5` is
        // identical for any two hoverers at the same x, so this is the
        // scenario that would still fail if the fix were correct on paper but
        // never actually wired into the spawn arm.
        let (app, entities) = spawn_hoverers(&[9.0, 9.0]);

        let phases: Vec<_> = entities
            .iter()
            .map(|&e| app.world().get::<Hoverer>(e).unwrap().attack_timer.elapsed())
            .collect();

        assert_ne!(
            phases[0], phases[1],
            "two hoverers spawned at the same x got identical phases: {phases:?}"
        );
    }

    #[test]
    fn every_hoverer_shares_the_same_attack_interval() {
        // Only the *phase* should vary between hoverers; a test that checked
        // only that phases differ would still pass if the fix accidentally
        // varied the interval too, which is precisely the bug being replaced.
        let (app, entities) = spawn_hoverers(&AUTHORED_X);

        for entity in entities {
            let duration = app
                .world()
                .get::<Hoverer>(entity)
                .unwrap()
                .attack_timer
                .duration();
            assert_eq!(duration, Duration::from_secs_f32(ATTACK_INTERVAL));
        }
    }

    #[test]
    fn hoverer_spawns_kinematic_not_static() {
        // `hover_and_aim` writes this entity's `Transform` - including a
        // `look_at` - every frame, unconditionally. `Kinematic` is what tells
        // Avian a body is moved by script rather than by the solver; `Static`
        // would be cheaper only in the sense that Avian would stop tracking it
        // at all, on the assumption that a static body never moves. It would
        // still compile, the collider would still exist, and this test is the
        // only thing that would catch it regressing back.
        let (app, entities) = spawn_hoverers(&[0.0]);

        assert_eq!(
            app.world().get::<RigidBody>(entities[0]),
            Some(&RigidBody::Kinematic)
        );
    }

    #[test]
    fn death_still_overwrites_the_body_type_with_dynamic() {
        // `on_enemy_died` does not branch on what `RigidBody` variant the
        // corpse had - it unconditionally `insert`s `Dynamic`, and `insert`
        // replaces whatever value is already there. That is the exact
        // mechanism that let `Dynamic` overwrite `Static` before this change;
        // it overwrites `Kinematic` for the identical reason, so switching the
        // spawn arm does not touch the death path at all.
        let (mut app, entities) = spawn_hoverers(&[0.0]);
        app.add_observer(on_enemy_died);
        // `on_enemy_died` plays a death sound, which needs the asset type
        // registered even though nothing in this test renders audio.
        app.init_asset::<bevy::audio::AudioSource>();
        let entity = entities[0];

        {
            let world = app.world_mut();
            let mut commands = world.commands();
            commands.trigger(Died { entity });
            world.flush();
        }

        assert_eq!(
            app.world().get::<RigidBody>(entity),
            Some(&RigidBody::Dynamic)
        );
    }
}
