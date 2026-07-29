//! The corridor, and the fights that gate progress along it.
//!
//! The level is a sequence of *sections*: a long walkway with floating side
//! ledges either side of it. You start on the first. Clear everything on it and
//! the next section rises out of the dark ahead, a little higher and a little
//! closer to the monolith, and the fight moves onto it.
//!
//! The interesting part is how "is this section cleared?" is answered. The
//! obvious design gives each wave a `Vec<Entity>` of its members, but then that
//! list has to be maintained as things die and it holds references that can
//! dangle. Instead, membership is a component - each enemy carries
//! `WaveMember(index)` - and the question becomes a query:
//!
//! ```ignore
//! Query<&WaveMember, With<Enemy>>   // anything still alive and in a wave
//! ```
//!
//! No list, no cleanup, and it composes with the corpse code for free: a dead
//! enemy loses its `Enemy` component, so it stops matching and stops counting
//! without a single line written to make that happen.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::checkpoint::Checkpoint;
use crate::enemy::{Enemy, EnemyKind, spawn_enemy};
use crate::level::{LevelMaterials, spawn_block};

/// How far below its destination a section starts.
const RISE_DEPTH: f32 = 40.0;
const RISE_SPEED: f32 = 6.0;
/// Breathing room between the last kill and the next section arriving, so the
/// world does not lurch the instant a fight ends.
const WAVE_DELAY: f32 = 2.5;

/// Walkway width. Narrow enough to read as a corridor rather than a field, wide
/// enough that dashing sideways is not instantly fatal.
const WALKWAY_WIDTH: f32 = 12.0;
const DECK_THICKNESS: f32 = 1.0;

/// One stretch of corridor: the walkway, and the ledges flanking it.
struct Section {
    /// Centre of the walkway, and how far it runs along Z.
    centre: Vec3,
    length: f32,
    /// Side ledges as `(offset from the walkway centre, size)`. Offsets rather
    /// than absolute positions, so moving a section is editing one number.
    ledges: &'static [(Vec3, Vec3)],
}

/// One stage of the encounter: a section to raise, and what waits on it.
struct Wave {
    /// `None` for the opening wave - you are already standing on section zero.
    section: Option<Section>,
    enemies: &'static [(EnemyKind, Vec3)],
}

/// The stretch you begin on. Listed separately from `WAVES` because it never
/// rises; putting it there would mean encoding "already built" as an absence.
const OPENING_SECTION: Section = Section {
    centre: Vec3::new(0.0, 0.0, -16.0),
    length: 52.0,
    ledges: &[
        (Vec3::new(-10.0, 3.0, -8.0), Vec3::new(7.0, 1.0, 7.0)),
        (Vec3::new(10.0, 4.5, -20.0), Vec3::new(7.0, 1.0, 7.0)),
    ],
};

/// Sections step down the -Z axis toward the monolith, each a little higher
/// than the last. The gaps between them are crossable with a double jump and a
/// dash and deliberately not without - which is what makes reaching the next
/// section feel like progress rather than walking.
const WAVES: &[Wave] = &[
    // Section 0. Already present, so no geometry to raise.
    Wave {
        section: None,
        enemies: &[
            (EnemyKind::Hoverer, Vec3::new(-9.0, 6.0, -14.0)),
            (EnemyKind::Hoverer, Vec3::new(9.0, 6.0, -26.0)),
            (EnemyKind::Chaser, Vec3::new(0.0, 2.0, -30.0)),
        ],
    },
    // Section 1: chasers close from ahead while hoverers hold the ledges.
    Wave {
        section: Some(Section {
            centre: Vec3::new(0.0, 4.0, -74.0),
            length: 44.0,
            ledges: &[
                (Vec3::new(-11.0, 3.5, -12.0), Vec3::new(7.0, 1.0, 7.0)),
                (Vec3::new(11.0, 5.0, 6.0), Vec3::new(7.0, 1.0, 7.0)),
            ],
        }),
        enemies: &[
            (EnemyKind::Hoverer, Vec3::new(-11.0, 9.0, -86.0)),
            (EnemyKind::Hoverer, Vec3::new(11.0, 10.5, -68.0)),
            (EnemyKind::Chaser, Vec3::new(-3.0, 6.0, -88.0)),
            (EnemyKind::Chaser, Vec3::new(3.0, 6.0, -88.0)),
        ],
    },
    // Section 2: longer, more ledges, and mostly chasers - by now you have the
    // movement to deal with them.
    Wave {
        section: Some(Section {
            centre: Vec3::new(0.0, 8.0, -132.0),
            length: 48.0,
            ledges: &[
                (Vec3::new(-12.0, 4.0, -14.0), Vec3::new(8.0, 1.0, 8.0)),
                (Vec3::new(12.0, 6.0, 0.0), Vec3::new(8.0, 1.0, 8.0)),
                (Vec3::new(-12.0, 8.0, 14.0), Vec3::new(8.0, 1.0, 8.0)),
            ],
        }),
        enemies: &[
            (EnemyKind::Hoverer, Vec3::new(-12.0, 14.0, -146.0)),
            (EnemyKind::Hoverer, Vec3::new(12.0, 15.0, -120.0)),
            (EnemyKind::Chaser, Vec3::new(-4.0, 10.0, -150.0)),
            (EnemyKind::Chaser, Vec3::new(0.0, 10.0, -144.0)),
            (EnemyKind::Chaser, Vec3::new(4.0, 10.0, -150.0)),
        ],
    },
];

pub struct EncounterPlugin;

impl Plugin for EncounterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WaveProgress>()
            .add_systems(Startup, start_first_section)
            .add_systems(Update, (check_wave_cleared, raise_sections));
    }
}

/// Which wave an enemy belongs to. The whole membership mechanism.
#[derive(Component)]
pub struct WaveMember(pub usize);

/// A piece of geometry on its way up. Removed once it arrives, which is also
/// what stops the raising system from considering it.
#[derive(Component)]
struct RisingSection {
    target_y: f32,
}

#[derive(Resource)]
struct WaveProgress {
    current: usize,
    /// Counts down after a wave clears. `None` while one is still being fought
    /// - an `Option` rather than a bool plus a timer, so the two cannot
    /// disagree with each other.
    countdown: Option<Timer>,
}

impl Default for WaveProgress {
    fn default() -> Self {
        Self {
            current: 0,
            countdown: None,
        }
    }
}

/// Section zero is built at its final height rather than raised - you are
/// standing on it before the game starts.
fn start_first_section(
    mut commands: Commands,
    assets: Res<AssetServer>,
    materials: Res<LevelMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    build_section(
        &mut commands,
        &mut meshes,
        &materials,
        &OPENING_SECTION,
        0.0,
        false,
    );
    spawn_wave(&mut commands, &assets, 0);
}

#[allow(clippy::too_many_arguments)]
fn check_wave_cleared(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    materials: Res<LevelMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut progress: ResMut<WaveProgress>,
    mut checkpoint: ResMut<Checkpoint>,
    alive: Query<&WaveMember, With<Enemy>>,
) {
    // Nothing left to trigger once the last wave is done.
    if progress.current + 1 >= WAVES.len() && progress.countdown.is_none() {
        return;
    }

    match progress.countdown.as_mut() {
        // A wave is in progress. It is cleared when nothing alive still claims
        // membership of it.
        None => {
            let remaining = alive.iter().filter(|m| m.0 == progress.current).count();
            if remaining == 0 {
                progress.countdown = Some(Timer::from_seconds(WAVE_DELAY, TimerMode::Once));
            }
        }
        // Cleared, waiting to bring the next section in.
        Some(timer) => {
            if !timer.tick(time.delta()).is_finished() {
                return;
            }
            progress.countdown = None;
            progress.current += 1;

            if let Some(section) = &WAVES[progress.current].section {
                build_section(
                    &mut commands,
                    &mut meshes,
                    &materials,
                    section,
                    RISE_DEPTH,
                    true,
                );
                // Reaching a section is what banks it. Falling now returns you
                // to the fight you are in rather than the one you finished.
                checkpoint.0 = section.centre + Vec3::Y * 3.0;
            }

            spawn_wave(&mut commands, &assets, progress.current);
        }
    }
}

/// Builds a walkway and its ledges, optionally starting `drop` units below
/// their destination so they can climb into place.
fn build_section(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &LevelMaterials,
    section: &Section,
    drop: f32,
    rising: bool,
) {
    // Walkway first, then each ledge - one iterator so the spawn logic below is
    // written once rather than duplicated for the two kinds of piece.
    let pieces = std::iter::once((
        section.centre,
        Vec3::new(WALKWAY_WIDTH, DECK_THICKNESS, section.length),
        materials.walkway.clone(),
        "Walkway",
    ))
    .chain(section.ledges.iter().map(|(offset, size)| {
        (
            section.centre + *offset,
            *size,
            materials.ledge.clone(),
            "Ledge",
        )
    }));

    for (centre, size, material, name) in pieces {
        let entity = spawn_block(
            commands,
            meshes,
            material,
            centre - Vec3::Y * drop,
            size,
            name,
        );

        if rising {
            commands.entity(entity).insert((
                RisingSection { target_y: centre.y },
                // Kinematic while moving: it must hold its own path regardless
                // of what stands on it, while still carrying things up. A
                // dynamic platform would sag under the player's weight and
                // drift when shot.
                RigidBody::Kinematic,
                LinearVelocity(Vec3::Y * RISE_SPEED),
            ));
        }
    }
}

/// Spawns a wave's enemies and tags them with their wave index.
///
/// `spawn_enemy` returns the entity precisely so this can attach `WaveMember`
/// without `enemy.rs` needing to know waves exist.
fn spawn_wave(commands: &mut Commands, assets: &AssetServer, index: usize) {
    for (kind, position) in WAVES[index].enemies {
        let enemy = spawn_enemy(commands, assets, *kind, *position);
        commands.entity(enemy).insert(WaveMember(index));
    }
}

fn raise_sections(
    mut commands: Commands,
    mut sections: Query<(Entity, &RisingSection, &mut Transform, &mut LinearVelocity)>,
) {
    for (entity, rising, mut transform, mut velocity) in &mut sections {
        if transform.translation.y < rising.target_y {
            velocity.0 = Vec3::Y * RISE_SPEED;
            continue;
        }

        // Snap to the exact height rather than keeping whatever overshoot the
        // last frame produced, then hand it back to the world as scenery.
        transform.translation.y = rising.target_y;
        velocity.0 = Vec3::ZERO;
        commands
            .entity(entity)
            .remove::<RisingSection>()
            .insert(RigidBody::Static);
    }
}
