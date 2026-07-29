//! Sky, sun, ambient light and fog - everything that decides the mood.
//!
//! This module knows nothing about anything else in the game, which is
//! deliberate. Fog is a component on the *camera* (owned by `player`), while
//! sky colour and the sun belong to the *world* (owned by `level`), and the two
//! must agree exactly or the horizon shows a visible seam. Since `level`
//! already depends on `player` through `enemy`, having `player` import the
//! palette from `level` would close a dependency cycle. Putting the shared
//! vocabulary in its own leaf module keeps the graph acyclic and gives the
//! palette one obvious home.

use bevy::light::{CascadeShadowConfigBuilder, GlobalAmbientLight};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;

/// Overall colour of the air. Cool and desaturated: warm fog reads as "dusty
/// afternoon", cool fog reads as "cold and getting dark".
pub const FOG_COLOR: Color = Color::srgb(0.26, 0.25, 0.31);

/// Tints the fog toward this colour where you are looking along the sun's
/// direction, producing a glow around it.
///
/// This is what makes the sun "barely visible" rather than absent - a low sun
/// hidden behind heavy fog is otherwise just darkness, and darkness with no
/// light source in it reads as a bug rather than as dusk.
const SUN_GLOW_COLOR: Color = Color::srgb(0.95, 0.45, 0.25);
/// Higher values tighten the glow into a smaller, brighter disc.
const SUN_GLOW_EXPONENT: f32 = 12.0;

/// Fog strength. Transmittance falls off as `exp(-(distance * density)^2)`.
///
/// Retuned for a corridor rather than an arena: 0.035 was right when nothing
/// was more than 30 units away, but it would erase the monolith entirely. At
/// 0.006 the ground underfoot stays crisp, the next section is hazy at 70
/// units, and the monolith at 300 survives only as a silhouette - which is
/// exactly as much of it as should be visible.
const FOG_DENSITY: f32 = 0.006;

/// Sun colour and strength. Low and warm: `AMBIENT_DAYLIGHT` is 10,000 lux, so
/// 1,800 is a sun most of the way through setting.
const SUN_COLOR: Color = Color::srgb(1.0, 0.62, 0.42);
const SUN_ILLUMINANCE: f32 = 1_800.0;

/// Fills the shadows. Cool and dim, so unlit faces go blue-grey rather than
/// black - pure black shadows read as broken lighting, not as darkness.
const AMBIENT_COLOR: Color = Color::srgb(0.45, 0.50, 0.68);
const AMBIENT_BRIGHTNESS: f32 = 220.0;

pub struct AtmospherePlugin;

impl Plugin for AtmospherePlugin {
    fn build(&self, app: &mut App) {
        app
            // Sky matches fog exactly, so distant geometry dissolves into the
            // horizon instead of ending against a differently coloured band.
            .insert_resource(ClearColor(FOG_COLOR))
            // `GlobalAmbientLight`, not `AmbientLight` - in 0.19 the latter is
            // a per-camera *component*, and only the global version is a
            // resource. Using the wrong one is a type error rather than a
            // silent no-op, which is the good outcome.
            .insert_resource(GlobalAmbientLight {
                color: AMBIENT_COLOR,
                brightness: AMBIENT_BRIGHTNESS,
                ..default()
            })
            .add_systems(Startup, spawn_sun);
    }
}

/// The fog component for the world camera.
///
/// Exposed as a function rather than a constant because `DistanceFog` is a
/// component the camera has to own, and this keeps the numbers here with the
/// rest of the palette rather than scattered into `player.rs`.
pub fn world_fog() -> DistanceFog {
    DistanceFog {
        color: FOG_COLOR,
        directional_light_color: SUN_GLOW_COLOR,
        directional_light_exponent: SUN_GLOW_EXPONENT,
        falloff: FogFalloff::ExponentialSquared {
            density: FOG_DENSITY,
        },
    }
}

fn spawn_sun(mut commands: Commands) {
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            color: SUN_COLOR,
            illuminance: SUN_ILLUMINANCE,
            shadow_maps_enabled: true,
            ..default()
        },
        // Deliberately low to the horizon. A high sun casts short shadows
        // straight down and reads as midday no matter what colour it is; a
        // raking one throws long shadows across the ground, which is most of
        // what makes a scene feel like evening.
        Transform::from_xyz(-60.0, 12.0, -40.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            // The corridor runs past 150 units. At the old 120 the far sections
            // received no shadows at all, which read as them being unlit.
            maximum_distance: 320.0,
            ..default()
        }
        .build(),
    ));
}
