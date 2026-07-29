//! Where the player comes back to.
//!
//! A leaf module that knows nothing, for the same reason `atmosphere` is one:
//! `player` reads this and `encounter` writes it, but `encounter` already
//! depends on `player` through `enemy`, so the shared value cannot live in
//! either without closing a cycle.
//!
//! It matters more in a corridor than it did in an arena. Falling off a single
//! open platform can reasonably drop you back where you started; falling off
//! the third section of a corridor and being sent to the first is a punishment
//! out of all proportion to the mistake.

use bevy::prelude::*;

pub struct CheckpointPlugin;

impl Plugin for CheckpointPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Checkpoint>();
    }
}

/// The point the player is returned to on death or on falling out of the world.
#[derive(Resource)]
pub struct Checkpoint(pub Vec3);

impl Default for Checkpoint {
    fn default() -> Self {
        Self(Vec3::new(0.0, 3.0, 0.0))
    }
}
