//! Ammunition and reloading.

use bevy::prelude::*;

use super::{AmmoPouch, Reloading, Weapon, WeaponInventory};
use crate::audio::play_sound;

/// Fills in ammo once a weapon's asset has finished loading.
///
/// The player is armed the frame they spawn, but magazine size and starting
/// reserve live in the asset, and assets load asynchronously - so slots start
/// empty and are topped up here. Retrying every frame is fine: `initialised`
/// means each slot is filled exactly once, and the work is a few integers.
pub fn initialise_ammo(
    weapons: Res<Assets<Weapon>>,
    mut players: Query<(&mut WeaponInventory, &mut AmmoPouch)>,
) {
    for (mut inventory, mut pouch) in &mut players {
        for slot in &mut inventory.slots {
            if slot.initialised {
                continue;
            }
            let Some(weapon) = weapons.get(&slot.weapon) else {
                continue;
            };

            slot.magazine = weapon.magazine_size;
            pouch.add(weapon.ammo, weapon.starting_reserve);
            slot.initialised = true;
        }
    }
}

/// Begins a reload, either because the player asked or because they ran dry.
///
/// Automatic on empty as well as manual on R: a shooter that makes you press
/// reload after every magazine, when there is never a reason not to, is just
/// asking you to press a button for no decision.
pub fn start_reload(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    assets: Res<AssetServer>,
    weapons: Res<Assets<Weapon>>,
    players: Query<(Entity, &WeaponInventory, &AmmoPouch), Without<Reloading>>,
) {
    for (entity, inventory, pouch) in &players {
        let Some(slot) = inventory.current() else {
            continue;
        };
        let Some(weapon) = weapons.get(&slot.weapon) else {
            continue;
        };

        let requested = keys.just_pressed(KeyCode::KeyR);
        let dry = slot.magazine == 0;
        if !requested && !dry {
            continue;
        }

        // Nothing to do if the magazine is already full, and nothing possible
        // if the pouch is empty. Without the second check, a player with no
        // reserve would restart a reload every frame forever.
        if slot.magazine >= weapon.magazine_size || pouch.get(weapon.ammo) == 0 {
            continue;
        }

        commands
            .entity(entity)
            .insert(Reloading(Timer::from_seconds(
                weapon.reload_time,
                TimerMode::Once,
            )));

        play_sound(&mut commands, assets.load("sounds/weapon_change.ogg"));
    }
}

pub fn finish_reload(
    mut commands: Commands,
    time: Res<Time>,
    weapons: Res<Assets<Weapon>>,
    mut players: Query<(Entity, &mut WeaponInventory, &mut AmmoPouch, &mut Reloading)>,
) {
    for (entity, mut inventory, mut pouch, mut reloading) in &mut players {
        if !reloading.0.tick(time.delta()).is_finished() {
            continue;
        }

        // Read what is needed from the asset before borrowing the inventory
        // mutably, since `current_mut` holds that borrow for the rest of the
        // block.
        let stats = inventory
            .current_weapon()
            .and_then(|handle| weapons.get(handle))
            .map(|weapon| (weapon.ammo, weapon.magazine_size));

        if let (Some((kind, magazine_size)), Some(slot)) = (stats, inventory.current_mut()) {
            let space = magazine_size.saturating_sub(slot.magazine);
            // `take` returns what was actually available, so a partial reload
            // near the end of a supply needs no special case.
            slot.magazine += pouch.take(kind, space);
        }

        // Removing the component is what ends the reload: firing queries
        // `Without<Reloading>`, so the player can shoot again purely because
        // they stopped matching this state.
        commands.entity(entity).remove::<Reloading>();
    }
}
