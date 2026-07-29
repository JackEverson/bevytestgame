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
