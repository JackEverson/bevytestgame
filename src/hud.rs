//! Health readout and crosshair.
//!
//! The HUD reads game state and never writes it. That one-way flow is what lets
//! you delete this whole module and still have a working game - useful for
//! headless tests, and a good sign the boundary is in the right place.

use bevy::prelude::*;

use crate::combat::{Damage, Health, HitLanded};
use crate::player::{DashCharges, MAX_DASHES, Player};
use crate::weapons::{AmmoPouch, Reloading, Weapon, WeaponInventory};

/// How long the hitmarker stays visible. Short on purpose - it should register
/// as a flash, not a decoration.
const HITMARKER_TIME: f32 = 0.12;
/// Damage flash fade time, and its peak opacity. Kept low: the flash has to
/// read as "you were hit" without blinding you during the fight that caused it.
const DAMAGE_FLASH_TIME: f32 = 0.4;
const DAMAGE_FLASH_ALPHA: f32 = 0.35;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud)
            .add_systems(
                Update,
                (
                    update_health,
                    update_dashes,
                    update_ammo,
                    update_crosshair,
                    fade_hitmarker,
                    fade_damage_flash,
                ),
            )
            .add_observer(show_hitmarker)
            .add_observer(show_damage_flash);
    }
}

#[derive(Component)]
struct HealthText;

#[derive(Component)]
struct Crosshair;

#[derive(Component)]
struct DashText;

#[derive(Component)]
struct AmmoText;

#[derive(Component)]
struct HitMarker(Timer);

#[derive(Component)]
struct DamageFlash(Timer);

fn spawn_hud(mut commands: Commands) {
    // Spawned first so it draws behind the rest of the HUD - UI nodes render in
    // spawn order, and a red wash over the crosshair would be worse than useless.
    commands.spawn((
        Name::new("DamageFlash"),
        DamageFlash(Timer::from_seconds(DAMAGE_FLASH_TIME, TimerMode::Once)),
        BackgroundColor(Color::srgba(0.8, 0.0, 0.0, 0.0)),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));

    commands.spawn((
        Name::new("HealthText"),
        HealthText,
        Text::new("100%"),
        TextFont {
            font_size: FontSize::Px(32.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(24.0),
            left: Val::Px(24.0),
            ..default()
        },
    ));

    // Charges are only meaningful if you can see how many you have left.
    commands.spawn((
        Name::new("DashText"),
        DashText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(20.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(64.0),
            left: Val::Px(24.0),
            ..default()
        },
    ));

    // Bottom right, opposite the health readout - the two things you glance at
    // most, kept as far apart as possible so neither hides the other.
    commands.spawn((
        Name::new("AmmoText"),
        AmmoText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(32.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(24.0),
            right: Val::Px(24.0),
            ..default()
        },
    ));

    // Centred by pushing the top-left corner to the middle of the screen and
    // then pulling back by half the image size.
    commands.spawn((
        Name::new("Crosshair"),
        Crosshair,
        ImageNode::default(),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(50.0),
            margin: UiRect {
                left: Val::Px(-16.0),
                top: Val::Px(-16.0),
                ..default()
            },
            width: Val::Px(32.0),
            height: Val::Px(32.0),
            ..default()
        },
    ));

    // Spawned once and hidden, rather than created and destroyed per hit.
    // Toggling visibility avoids allocating a UI node during combat.
    commands.spawn((
        Name::new("HitMarker"),
        HitMarker(Timer::from_seconds(HITMARKER_TIME, TimerMode::Once)),
        ImageNode::default(),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(50.0),
            margin: UiRect {
                left: Val::Px(-24.0),
                top: Val::Px(-24.0),
                ..default()
            },
            width: Val::Px(48.0),
            height: Val::Px(48.0),
            ..default()
        },
    ));
}

fn show_hitmarker(
    _hit: On<HitLanded>,
    assets: Res<AssetServer>,
    mut markers: Query<(&mut HitMarker, &mut Visibility, &mut ImageNode)>,
) {
    for (mut marker, mut visibility, mut image) in &mut markers {
        if image.image == Handle::default() {
            image.image = assets.load("sprites/hit.png");
        }
        // Reset rather than tick from wherever it was, so rapid hits keep it
        // lit instead of letting it blink out mid-burst.
        marker.0.reset();
        *visibility = Visibility::Visible;
    }
}

/// Flashes the screen when the *player* takes damage.
///
/// `Damage` is fired at everything that gets hurt, so the filter matters: without
/// it the screen would flash red every time you shot an enemy.
fn show_damage_flash(
    damage: On<Damage>,
    players: Query<(), With<Player>>,
    mut flashes: Query<(&mut DamageFlash, &mut BackgroundColor)>,
) {
    if players.get(damage.entity).is_err() {
        return;
    }

    for (mut flash, mut colour) in &mut flashes {
        flash.0.reset();
        colour.0.set_alpha(DAMAGE_FLASH_ALPHA);
    }
}

fn fade_damage_flash(
    time: Res<Time>,
    mut flashes: Query<(&mut DamageFlash, &mut BackgroundColor)>,
) {
    for (mut flash, mut colour) in &mut flashes {
        if flash.0.is_finished() {
            continue;
        }
        flash.0.tick(time.delta());
        // Linear fade from full alpha to nothing over the timer's life.
        let remaining = 1.0 - flash.0.fraction();
        colour.0.set_alpha(DAMAGE_FLASH_ALPHA * remaining);
    }
}

fn fade_hitmarker(time: Res<Time>, mut markers: Query<(&mut HitMarker, &mut Visibility)>) {
    for (mut marker, mut visibility) in &mut markers {
        if *visibility == Visibility::Hidden {
            continue;
        }
        if marker.0.tick(time.delta()).is_finished() {
            *visibility = Visibility::Hidden;
        }
    }
}

fn update_health(
    players: Query<&Health, (With<Player>, Changed<Health>)>,
    mut text: Query<&mut Text, With<HealthText>>,
) {
    // `Changed<Health>` means this does nothing on the vast majority of frames.
    let Ok(health) = players.single() else {
        return;
    };

    for mut text in &mut text {
        **text = format!("{}%", health.current.max(0.0) as i32);
    }
}

fn update_dashes(
    players: Query<&DashCharges, (With<Player>, Changed<DashCharges>)>,
    mut text: Query<&mut Text, With<DashText>>,
) {
    let Ok(charges) = players.single() else {
        return;
    };

    // Filled and empty pips read faster than a number when you are mid-fight.
    let pips: String = (0..MAX_DASHES)
        .map(|i| if i < charges.remaining { '*' } else { '-' })
        .collect();

    for mut text in &mut text {
        **text = format!("DASH {pips}");
    }
}

/// Ammo, or a reload indicator while one is running.
///
/// Not gated on `Changed` like the health and dash readouts: `Reloading` is a
/// separate component whose presence has to be checked every frame anyway, so
/// there is no single thing to watch for change.
fn update_ammo(
    weapons: Res<Assets<Weapon>>,
    players: Query<(&WeaponInventory, &AmmoPouch, Option<&Reloading>), With<Player>>,
    mut text: Query<&mut Text, With<AmmoText>>,
) {
    let Ok((inventory, pouch, reloading)) = players.single() else {
        return;
    };
    let Some(slot) = inventory.current() else {
        return;
    };
    let Some(weapon) = weapons.get(&slot.weapon) else {
        return;
    };

    let label = if reloading.is_some() {
        "RELOADING".to_string()
    } else {
        // The reserve shown is the shared pool for this weapon's ammo kind,
        // not a per-gun number - switching to another weapon of the same kind
        // shows the same reserve, which is the intent.
        format!("{} / {}", slot.magazine, pouch.get(weapon.ammo))
    };

    for mut text in &mut text {
        if **text != label {
            **text = label.clone();
        }
    }
}

/// Each weapon carries its own crosshair, so switching weapons changes it.
fn update_crosshair(
    assets: Res<AssetServer>,
    weapons: Res<Assets<Weapon>>,
    inventories: Query<&WeaponInventory, With<Player>>,
    mut crosshairs: Query<&mut ImageNode, With<Crosshair>>,
) {
    let Ok(inventory) = inventories.single() else {
        return;
    };
    let Some(weapon) = inventory.current_weapon().and_then(|h| weapons.get(h)) else {
        return;
    };

    for mut image in &mut crosshairs {
        let handle = assets.load(weapon.crosshair.clone());
        // Only write when it actually differs - assigning every frame would
        // trigger change detection on the UI node sixty times a second.
        if image.image != handle {
            image.image = handle;
        }
    }
}
