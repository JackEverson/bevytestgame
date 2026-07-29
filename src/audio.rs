//! One-shot sound playback.
//!
//! The Godot original hand-rolls a pool of twelve `AudioStreamPlayer` nodes and
//! recycles them as they finish. Bevy needs none of that: an entity carrying an
//! `AudioPlayer` with `PlaybackSettings::DESPAWN` cleans itself up when the
//! sound ends, so "playing a sound" is just spawning an entity.

use bevy::audio::Volume;
use bevy::prelude::*;
use rand::Rng;

pub struct GameAudioPlugin;

impl Plugin for GameAudioPlugin {
    fn build(&self, app: &mut App) {
        // The original sets every player to -10dB. A global volume is the
        // equivalent, and keeps the mixing decision in one place.
        app.insert_resource(GlobalVolume::new(Volume::Linear(0.3)));
    }
}

/// Plays a sound once, with slight random pitch variation.
///
/// The pitch jitter matches the original's `randf_range(0.9, 1.1)`, and matters
/// more than it sounds: firing a weapon repeatedly at exactly one pitch is the
/// single most obvious way for a game to sound cheap.
pub fn play_sound(commands: &mut Commands, source: Handle<AudioSource>) {
    let speed = rand::rng().random_range(0.9..1.1);

    commands.spawn((
        AudioPlayer(source),
        PlaybackSettings::DESPAWN.with_speed(speed),
    ));
}

/// Plays one sound chosen at random from a slice.
///
/// The original encodes this as a comma-separated string
/// (`"jump_a.ogg, jump_b.ogg, jump_c.ogg"`) parsed at runtime. A slice does the
/// same job without the parsing, and a typo becomes a compile error rather than
/// a silent failure to play anything.
pub fn play_random(commands: &mut Commands, sources: &[Handle<AudioSource>]) {
    if sources.is_empty() {
        return;
    }
    let index = rand::rng().random_range(0..sources.len());
    play_sound(commands, sources[index].clone());
}
