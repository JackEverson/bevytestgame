//! Health and damage.
//!
//! This module is deliberately tiny and knows nothing about weapons, enemies or
//! the player. Anything that can be hurt gets a [`Health`]; anything that hurts
//! things triggers a [`Damage`] event at it. That one indirection is what stops
//! the weapon code from needing to know an enemy exists, and vice versa - so a
//! new damage source (explosion, lava, fall damage) needs no changes here.

use bevy::prelude::*;

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(apply_damage);
    }
}

/// Attached to anything that can be destroyed.
#[derive(Component, Debug)]
pub struct Health {
    pub current: f32,
    pub max: f32,
}

impl Health {
    pub fn new(max: f32) -> Self {
        Self { current: max, max }
    }
}

/// Triggered at an entity to hurt it.
///
/// An `EntityEvent` rather than a buffered message: damage is targeted at one
/// specific entity and should resolve immediately, so observers are the right
/// tool. Buffered messages would introduce a frame of latency and force every
/// listener to filter by entity itself.
#[derive(EntityEvent)]
pub struct Damage {
    pub entity: Entity,
    pub amount: f32,
}

/// Triggered when the player's own shot connects with something damageable.
///
/// Not an `EntityEvent`: the listener is the HUD, which cares that *a* hit
/// landed, not what took it. Fired by the weapon code rather than by
/// `apply_damage`, because "I hit something" is specifically about the
/// player's shots - firing it for all damage would flash a hitmarker every
/// time an enemy shot *you*.
#[derive(Event)]
pub struct HitLanded;

/// Triggered at an entity when its health reaches zero.
///
/// Separate from `Damage` so that each feature decides for itself what dying
/// means - the enemy despawns, the player restarts the level - without this
/// module needing to know about either.
#[derive(EntityEvent)]
pub struct Died {
    pub entity: Entity,
}

fn apply_damage(damage: On<Damage>, mut healths: Query<&mut Health>, mut commands: Commands) {
    let Ok(mut health) = healths.get_mut(damage.entity) else {
        return;
    };

    // Guard against a second hit landing in the same frame as the killing blow
    // and triggering `Died` twice.
    if health.current <= 0.0 {
        return;
    }

    health.current -= damage.amount;

    if health.current <= 0.0 {
        commands.trigger(Died {
            entity: damage.entity,
        });
    }
}
