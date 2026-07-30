//! A Bevy recreation of Kenney's Starter Kit FPS (originally Godot).
//!
//! Structure: one module per feature, each exposing a `Plugin` that owns its own
//! components, resources and systems. `main.rs` does nothing but assemble them,
//! so the whole shape of the game is visible in one screen of code.

mod animation;
mod atmosphere;
mod audio;
mod checkpoint;
mod combat;
mod diagnostics;
mod encounter;
mod enemy;
mod hud;
mod level;
mod pickup;
mod player;
mod projectile;
mod ragdoll;
#[cfg(test)]
mod test_support;
mod weapons;

use avian3d::prelude::*;
use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "bevytestgame".into(),
                ..default()
            }),
            ..default()
        }))
        // Physics is registered here rather than inside a feature plugin: it is
        // infrastructure that several features depend on, not a feature itself.
        .add_plugins(PhysicsPlugins::default())
        .add_plugins((
            animation::CharacterAnimationPlugin,
            atmosphere::AtmospherePlugin,
            audio::GameAudioPlugin,
            checkpoint::CheckpointPlugin,
            combat::CombatPlugin,
            diagnostics::GameDiagnosticsPlugin,
            level::LevelPlugin,
            projectile::ProjectilePlugin,
            ragdoll::RagdollPlugin,
            player::PlayerPlugin,
            weapons::WeaponsPlugin,
            enemy::EnemyPlugin,
            encounter::EncounterPlugin,
            pickup::PickupPlugin,
            hud::HudPlugin,
        ))
        .run();
}
