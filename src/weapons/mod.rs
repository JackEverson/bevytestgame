//! Weapons: data-driven stats, a first-person viewmodel, firing and ammo.
//!
//! Split by reason-to-change: `asset` defines the data format, `viewmodel` is
//! presentation, `firing` is mechanics, `reload` is ammo handling. Adding a
//! scope would touch only `viewmodel`; changing damage falloff, only `firing`.

pub mod asset;
mod firing;
mod melee;
mod reload;
mod viewmodel;

pub use melee::MeleeSwing;

use bevy::prelude::*;
use std::collections::HashMap;

pub use asset::{AmmoKind, Weapon};

use asset::WeaponLoader;

pub struct WeaponsPlugin;

impl Plugin for WeaponsPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<Weapon>()
            .init_asset_loader::<WeaponLoader>()
            .add_systems(Startup, firing::init_impact_assets)
            .add_systems(Update, arm_new_players)
            .add_systems(
                Update,
                (
                    viewmodel::attach_holder,
                    viewmodel::switch_weapon,
                    viewmodel::rebuild_viewmodel,
                    viewmodel::apply_viewmodel_layer,
                    viewmodel::sway_viewmodel,
                    // Ammo is filled in before firing can consume it, and the
                    // reload finishes before the next shot is considered.
                    reload::initialise_ammo,
                    reload::finish_reload,
                    melee::start_melee,
                    melee::resolve_melee,
                    // Commands are queued, not applied immediately, so something must
                    // flush the `MeleeSwing` insert before `fire`'s `Without<MeleeSwing>`
                    // query can see it. Bevy's default schedule settings already insert a
                    // sync point on this exact edge (`auto_insert_apply_deferred`, on by
                    // default), so this line changes nothing about how the schedule runs
                    // today - it is written out so the guarantee keeps holding even if that
                    // default, or these systems' use of `Commands`, ever changes.
                    ApplyDeferred,
                    firing::fire,
                    reload::start_reload,
                    firing::tick_impacts,
                    // After sway, which writes the same transform every frame.
                    // The swing overwrites it outright for the duration.
                    melee::swing_viewmodel,
                )
                    .chain(),
            );
    }
}

/// One weapon as the player actually holds it.
///
/// The distinction that matters: `Handle<Weapon>` points at the *definition* -
/// shared, immutable, identical for everyone carrying that gun. `magazine` and
/// `reserve` are *this* player's state. Putting rounds-remaining in the asset
/// would have two players sharing one magazine.
pub struct WeaponSlot {
    pub weapon: Handle<Weapon>,
    /// Rounds physically in *this* weapon. Genuinely per-gun: swapping away
    /// and back should not lose a half-spent magazine.
    pub magazine: u32,
    /// Ammo counts come from the asset, which may not have loaded when the
    /// player is armed. This marks a slot still waiting to be filled.
    pub initialised: bool,
}

impl WeaponSlot {
    fn new(weapon: Handle<Weapon>) -> Self {
        Self {
            weapon,
            magazine: 0,
            initialised: false,
        }
    }
}

/// Reserve ammunition, pooled by kind.
///
/// Reserves live here rather than on each weapon slot because they are shared:
/// two weapons chambered for `Shells` draw from the same supply. That is what
/// makes weapon choice a resource decision rather than only a damage one.
#[derive(Component, Default)]
pub struct AmmoPouch(HashMap<AmmoKind, u32>);

impl AmmoPouch {
    pub fn get(&self, kind: AmmoKind) -> u32 {
        self.0.get(&kind).copied().unwrap_or(0)
    }

    pub fn add(&mut self, kind: AmmoKind, amount: u32) {
        *self.0.entry(kind).or_insert(0) += amount;
    }

    /// Removes up to `amount` and returns how much was actually available.
    /// Returning the taken amount rather than a bool means partial reloads -
    /// the normal case when running low - need no special handling.
    pub fn take(&mut self, kind: AmmoKind, amount: u32) -> u32 {
        let held = self.get(kind);
        let taken = held.min(amount);
        self.0.insert(kind, held - taken);
        taken
    }
}

/// Every weapon the player owns, plus which one is in hand.
///
/// A component on the player rather than a global resource: an enemy or a second
/// player would each want their own, and that should not require rewriting this.
#[derive(Component, Default)]
pub struct WeaponInventory {
    pub slots: Vec<WeaponSlot>,
    pub current: usize,
    /// Set when the equipped weapon changes, cleared once the viewmodel has
    /// been rebuilt. Avoids tearing down and respawning the model every frame.
    pub dirty: bool,
}

impl WeaponInventory {
    pub fn current(&self) -> Option<&WeaponSlot> {
        self.slots.get(self.current)
    }

    pub fn current_mut(&mut self) -> Option<&mut WeaponSlot> {
        self.slots.get_mut(self.current)
    }

    /// Convenience for the many places that only want the definition.
    pub fn current_weapon(&self) -> Option<&Handle<Weapon>> {
        self.current().map(|slot| &slot.weapon)
    }
}

/// Counts down between shots.
#[derive(Component, Default)]
pub struct WeaponCooldown(pub Timer);

/// Present only while a reload is in progress.
///
/// Firing queries `Without<Reloading>`, so this gates shooting without a single
/// `if` in the firing code - a reloading player simply is not in the query.
#[derive(Component)]
pub struct Reloading(pub Timer);

/// The entity weapon models are parented to. Lives under the viewmodel camera.
#[derive(Component)]
pub struct WeaponHolder;

/// Gives every newly spawned player a starting loadout.
///
/// Reacting to `Added<Player>` rather than doing this in `spawn_player` keeps
/// the dependency pointing one way: weapons know about the player, the player
/// knows nothing about weapons. It also sidesteps startup ordering entirely,
/// and handles a player respawned later in the game for free.
fn arm_new_players(
    mut commands: Commands,
    assets: Res<AssetServer>,
    players: Query<Entity, Added<crate::player::Player>>,
) {
    if players.is_empty() {
        return;
    }

    // Loaded by path. The files are data, so adding `shotgun.weapon.ron` plus
    // one line here is the entire cost of a new weapon.
    let paths = ["weapons/blaster.weapon.ron", "weapons/repeater.weapon.ron"];

    for player in &players {
        let slots = paths
            .iter()
            .map(|path| WeaponSlot::new(assets.load(*path)))
            .collect();

        commands.entity(player).insert((
            WeaponInventory {
                slots,
                current: 0,
                dirty: true,
            },
            AmmoPouch::default(),
            // Starts already elapsed, so the first shot is not delayed.
            WeaponCooldown(Timer::from_seconds(0.0, TimerMode::Once)),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_returns_what_was_available_not_what_was_asked() {
        let mut pouch = AmmoPouch::default();
        pouch.add(AmmoKind::Shells, 4);

        // The partial-reload case: asked for a full magazine, only four left.
        assert_eq!(pouch.take(AmmoKind::Shells, 6), 4);
        assert_eq!(pouch.get(AmmoKind::Shells), 0);
    }

    #[test]
    fn take_from_an_unheld_kind_yields_nothing() {
        let mut pouch = AmmoPouch::default();
        assert_eq!(pouch.take(AmmoKind::Cells, 10), 0);
    }

    #[test]
    fn kinds_pool_separately() {
        let mut pouch = AmmoPouch::default();
        pouch.add(AmmoKind::Shells, 10);
        pouch.add(AmmoKind::Cells, 20);

        pouch.take(AmmoKind::Shells, 10);

        assert_eq!(pouch.get(AmmoKind::Shells), 0);
        assert_eq!(pouch.get(AmmoKind::Cells), 20);
    }

    /// Demonstrates the command-flush mechanism the `ApplyDeferred` line in
    /// `WeaponsPlugin::build` relies on, with two toy systems standing in for
    /// `start_melee` and `fire` rather than the real weapons schedule: one
    /// inserts a marker via `Commands`, the other counts entities the marker
    /// has not reached.
    ///
    /// Bevy 0.19's schedules auto-insert a sync point after any `.chain()`'d
    /// system that uses `Commands`
    /// (`ScheduleBuildSettings::auto_insert_apply_deferred`, on by default -
    /// the same setting the real `Update` schedule above relies on). The
    /// first assertion below is that default at work: a plain `.chain()`
    /// already flushes, with no `ApplyDeferred` written by hand. The
    /// remaining two turn the default off to expose the primitive
    /// underneath it - with no sync point at all a later system reads stale
    /// state, and an explicit `ApplyDeferred` fixes that on its own.
    #[test]
    fn apply_deferred_is_what_makes_a_chained_system_see_a_queued_insert() {
        #[derive(Component)]
        struct Marker;
        // Distinguishes the entity this test cares about from anything else
        // a bare `World` might contain, so the count below is exactly one.
        #[derive(Component)]
        struct Subject;
        #[derive(Resource, Default)]
        struct UnmarkedCount(usize);

        fn insert_marker(mut commands: Commands, subjects: Query<Entity, With<Subject>>) {
            for entity in &subjects {
                commands.entity(entity).insert(Marker);
            }
        }

        fn count_unmarked(
            mut count: ResMut<UnmarkedCount>,
            subjects: Query<(), (With<Subject>, Without<Marker>)>,
        ) {
            count.0 = subjects.iter().count();
        }

        fn unmarked_count_after(configure: impl FnOnce(&mut Schedule)) -> usize {
            let mut world = World::new();
            world.init_resource::<UnmarkedCount>();
            world.spawn(Subject);

            let mut schedule = Schedule::default();
            configure(&mut schedule);
            schedule.run(&mut world);

            world.resource::<UnmarkedCount>().0
        }

        // Bevy's default settings already flush a plain chain: no explicit
        // `ApplyDeferred`, yet the insert is visible to the next system.
        let synced_by_default = unmarked_count_after(|schedule| {
            schedule.add_systems((insert_marker, count_unmarked).chain());
        });
        assert_eq!(
            synced_by_default, 0,
            "Bevy 0.19's default auto-insert pass should already flush a plain .chain()"
        );

        // With that default switched off, the classic hazard reappears: no
        // sync point exists anywhere, so the second system still sees the
        // pre-insert world.
        let unsynced_without_any_flush = unmarked_count_after(|schedule| {
            schedule.set_build_settings(bevy::ecs::schedule::ScheduleBuildSettings {
                auto_insert_apply_deferred: false,
                ..Default::default()
            });
            schedule.add_systems((insert_marker, count_unmarked).chain());
        });
        assert_eq!(
            unsynced_without_any_flush, 1,
            "with no flush at all the insert should not be visible yet"
        );

        // Restoring a flush - this time an explicit one, exactly what
        // `WeaponsPlugin::build` places between the melee systems and
        // `firing::fire` - closes the gap on its own, independent of the
        // auto-insert default.
        let synced_by_explicit_flush = unmarked_count_after(|schedule| {
            schedule.set_build_settings(bevy::ecs::schedule::ScheduleBuildSettings {
                auto_insert_apply_deferred: false,
                ..Default::default()
            });
            schedule.add_systems((insert_marker, ApplyDeferred, count_unmarked).chain());
        });
        assert_eq!(
            synced_by_explicit_flush, 0,
            "an explicit ApplyDeferred should flush the insert on its own"
        );
    }

    /// Registers `WeaponsPlugin` on a bare `test_app()` and checks its
    /// `Startup` system actually ran - the case `test_support::advance`'s
    /// lazy warm-up exists for. `init_impact_assets` is the concrete risk: it
    /// is a `Startup` system, and `firing::fire` takes its output as a plain
    /// `Res`, which panics rather than skipping if the resource is missing.
    ///
    /// Everything above `WeaponsPlugin` is what the plugin's systems need to
    /// run at all under `MinimalPlugins`, not what the assertion is about:
    /// an `AssetServer`, the two asset stores `init_impact_assets` writes to,
    /// and the button inputs `firing::fire` and the viewmodel systems read.
    #[test]
    fn weapons_plugin_populates_impact_assets_through_the_normal_registration_path() {
        let mut app = crate::test_support::test_app();
        app.add_plugins(bevy::asset::AssetPlugin::default());
        app.init_asset::<Mesh>();
        app.init_asset::<StandardMaterial>();
        app.init_resource::<ButtonInput<KeyCode>>();
        app.init_resource::<ButtonInput<MouseButton>>();
        app.add_plugins(avian3d::prelude::PhysicsPlugins::default());
        app.add_plugins(WeaponsPlugin);

        crate::test_support::advance(&mut app, 0.0);

        assert!(app.world().contains_resource::<firing::ImpactAssets>());
    }
}
