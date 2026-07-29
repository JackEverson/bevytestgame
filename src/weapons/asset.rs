//! The `Weapon` asset and its RON loader.
//!
//! The best structural idea in the Godot original is that a weapon is *data*, a
//! `.tres` resource, not a script. This is the Bevy equivalent: a custom asset
//! type loaded from `.weapon.ron` files. Adding a weapon means adding a data
//! file - no code changes, no recompile, and it hot-reloads.
//!
//! Vectors are plain arrays rather than `Vec3`, because `Vec3`'s serde support
//! depends on a Bevy feature flag. Keeping the wire format primitive means the
//! file can never fail to parse for a reason that isn't about its contents.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::Deserialize;

/// What a weapon feeds on.
///
/// Two weapons sharing a kind share a reserve pool, which is the whole point:
/// it makes "which gun do I use on this" a resource decision rather than just a
/// damage comparison. In RON these are written bare - `ammo: Shells`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum AmmoKind {
    Shells,
    Cells,
}

impl AmmoKind {
    /// Every kind, for systems that need to iterate them - drop tables, HUD.
    /// A const list rather than a derive so adding a kind is a compile error
    /// everywhere it needs handling, instead of a silent omission.
    pub const ALL: [AmmoKind; 2] = [AmmoKind::Shells, AmmoKind::Cells];
}

#[derive(Asset, TypePath, Debug, Deserialize)]
pub struct Weapon {
    pub name: String,

    /// Asset paths, resolved to handles when the weapon is equipped.
    pub model: String,
    pub sound: String,
    pub crosshair: String,

    /// Where the model sits on screen, in view space.
    pub model_offset: [f32; 3],
    /// Euler angles in degrees - the original stores them this way, and degrees
    /// are far easier to author by hand than radians.
    pub model_rotation: [f32; 3],
    /// Uniform scale of the on-screen model. Kenney's models are authored at
    /// roughly one unit per metre, which fills the screen at arm's length, so
    /// this is doing real work rather than sitting at 1.0.
    pub model_scale: f32,

    pub ammo: AmmoKind,
    /// Rounds a full magazine holds. One trigger pull costs one round
    /// regardless of `shot_count` - a shotgun shell throws three pellets but is
    /// still one shell.
    pub magazine_size: u32,
    /// Added to the player's pouch when this weapon is first acquired.
    pub starting_reserve: u32,
    pub reload_time: f32,

    pub cooldown: f32,
    pub max_distance: f32,
    pub damage: f32,
    /// Lateral scatter at maximum range. 0 means perfectly accurate.
    pub spread: f32,
    /// Pellets per trigger pull - 3 makes the blaster a shotgun.
    pub shot_count: u32,
    /// Random camera kick per shot, as (pitch, yaw) in radians.
    pub kick_min: [f32; 2],
    pub kick_max: [f32; 2],
}

impl Weapon {
    pub fn model_offset(&self) -> Vec3 {
        Vec3::from_array(self.model_offset)
    }

    pub fn model_rotation(&self) -> Quat {
        let [x, y, z] = self.model_rotation;
        Quat::from_euler(
            EulerRot::XYZ,
            x.to_radians(),
            y.to_radians(),
            z.to_radians(),
        )
    }
}

/// `TypePath` is required by `AssetLoader` so Bevy can name the loader in
/// diagnostics.
#[derive(Default, TypePath)]
pub struct WeaponLoader;

impl AssetLoader for WeaponLoader {
    type Asset = Weapon;
    type Settings = ();
    /// `BevyError` has a blanket `From` for any standard error, so both the IO
    /// and parse failures below convert with `?` and no custom error enum.
    type Error = BevyError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Weapon, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(ron::de::from_bytes(&bytes)?)
    }

    /// A compound extension, so `.ron` files for other purposes are not fed to
    /// this loader by mistake.
    fn extensions(&self) -> &[&str] {
        &["weapon.ron"]
    }
}
