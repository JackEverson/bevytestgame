//! Frame-rate readout, toggled with F3.
//!
//! Exists so performance claims can be checked rather than asserted. The horde
//! work raises enemy counts well past what the current systems were written
//! for, and every mitigation there is meant to be justified against a number.
//!
//! On screen rather than logged: a hitch while a wave spawns is something you
//! see and then want the number for, which is no use if it scrolled past in a
//! terminal three seconds ago.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;

pub struct GameDiagnosticsPlugin;

impl Plugin for GameDiagnosticsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .init_resource::<WorstFrameMs>()
            .add_systems(Startup, spawn_readout)
            .add_systems(
                Update,
                (
                    toggle_readout,
                    // After the plugin's own system, so the raw reading this
                    // takes is the frame that just happened rather than
                    // whatever was left over from the previous one.
                    update_readout.after(FrameTimeDiagnosticsPlugin::diagnostic_system),
                ),
            );
    }
}

#[derive(Component)]
struct FpsText;

/// Worst single frame time seen since the readout was last switched on, in ms.
///
/// Latches the raw per-frame reading rather than the smoothed fps figure:
/// smoothing is an EMA, which relaxes back within a handful of frames -
/// exactly what makes a spawn-hitch invisible if this only reported the
/// smoothed value.
#[derive(Resource, Default)]
struct WorstFrameMs(f32);

fn spawn_readout(mut commands: Commands) {
    commands.spawn((
        Name::new("FpsText"),
        FpsText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        // Top right, clear of the crosshair and both bottom-corner readouts.
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.0),
            right: Val::Px(12.0),
            ..default()
        },
        // Off by default: it is a tool, not part of the game.
        Visibility::Hidden,
    ));
}

fn toggle_readout(
    keys: Res<ButtonInput<KeyCode>>,
    mut worst: ResMut<WorstFrameMs>,
    mut readouts: Query<&mut Visibility, With<FpsText>>,
) {
    if !keys.just_pressed(KeyCode::F3) {
        return;
    }

    for mut visibility in &mut readouts {
        *visibility = match *visibility {
            Visibility::Hidden => Visibility::Visible,
            _ => Visibility::Hidden,
        };

        // Reset only on the transition to visible, not to hidden: turning the
        // readout off should not throw away what it just measured, but turning
        // it back on should start a clean window. That is the intended
        // workflow - press F3, trigger the wave, read the worst figure - and
        // it only works if each session starts from zero.
        if *visibility == Visibility::Visible {
            worst.0 = 0.0;
        }
    }
}

fn update_readout(
    diagnostics: Res<DiagnosticsStore>,
    mut worst: ResMut<WorstFrameMs>,
    mut readouts: Query<(&mut Text, &Visibility), With<FpsText>>,
) {
    let Some(fps) = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|fps| fps.smoothed())
    else {
        return;
    };

    for (mut text, visibility) in &mut readouts {
        // Formatting a string - and updating the latch - for a hidden node is
        // pure waste, and a spike from a period nobody was watching is noise
        // rather than a finding.
        if *visibility == Visibility::Hidden {
            continue;
        }

        // Raw `value()`, not `smoothed()`: see `WorstFrameMs` for why the two
        // are not interchangeable here.
        if let Some(frame_ms) = diagnostics
            .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
            .and_then(|frame_time| frame_time.value())
        {
            worst.0 = worst.0.max(frame_ms as f32);
        }

        // Plain ASCII separator: U+00B7 (middle dot) has no glyph in the HUD
        // font and renders as a tofu box on screen.
        **text = format!("{fps:.0} fps | worst {:.1} ms", worst.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{advance, press_key, test_app};

    /// Drives `toggle_readout` in isolation, not the full `GameDiagnosticsPlugin`.
    ///
    /// The plugin also pulls in `FrameTimeDiagnosticsPlugin`, which the toggle
    /// itself does not touch. Spawning the `FpsText` entity and system by hand
    /// keeps the test scoped to the one thing it is actually checking: the
    /// toggle's own logic.
    #[test]
    fn f3_flips_visibility_hidden_then_visible_then_hidden() {
        let mut app = test_app();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<WorstFrameMs>()
            .add_systems(Update, toggle_readout);

        let readout = app.world_mut().spawn((FpsText, Visibility::Hidden)).id();

        press_key(&mut app, KeyCode::F3);
        advance(&mut app, 0.0);
        assert_eq!(
            *app.world().get::<Visibility>(readout).unwrap(),
            Visibility::Visible,
            "first F3 press should reveal the readout"
        );

        press_key(&mut app, KeyCode::F3);
        advance(&mut app, 0.0);
        assert_eq!(
            *app.world().get::<Visibility>(readout).unwrap(),
            Visibility::Hidden,
            "second F3 press should hide the readout again"
        );
    }

    /// Drives `update_readout` against the real `FrameTimeDiagnosticsPlugin`,
    /// unlike the toggle test above - the latch is only worth testing against
    /// an actual measurement pipeline, since the whole point is what it does
    /// with a genuine slow-frame reading rather than a value handed to it
    /// directly. `test_support::advance` drives `Time<Real>`, which is exactly
    /// what `FrameTimeDiagnosticsPlugin`'s own system reads its delta from, so
    /// a single long `advance` is a real synthesised spike, not a simulation
    /// of one.
    #[test]
    fn the_worst_frame_latch_holds_a_spike_rather_than_decaying() {
        let mut app = test_app();
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .init_resource::<WorstFrameMs>()
            .add_systems(
                Update,
                update_readout.after(FrameTimeDiagnosticsPlugin::diagnostic_system),
            );

        // Visible from the start: this test is about the latch, not the
        // toggle, so there is no need to press F3 to get there.
        app.world_mut()
            .spawn((FpsText, Text::new(""), Visibility::Visible));

        // One 500ms frame - the spawn-hitch this feature exists to catch.
        advance(&mut app, 0.5);
        let worst = app.world().resource::<WorstFrameMs>().0;
        assert!(
            (490.0..510.0).contains(&worst),
            "expected the latch to hold ~500ms from the slow frame, got {worst}"
        );

        // A run of ordinary frames afterward. `smoothed()` would already have
        // relaxed most of the way back down by now - that is fine for the fps
        // line, but the latch exists precisely so this run of fast frames
        // cannot erase what the slow one recorded.
        for _ in 0..5 {
            advance(&mut app, 0.016);
        }
        let worst_after = app.world().resource::<WorstFrameMs>().0;
        assert_eq!(
            worst_after, worst,
            "the latch should hold the worst frame rather than decay toward faster ones that followed it"
        );
    }

    /// Unlike the latch test above, this drives `toggle_readout` alone with a
    /// pre-seeded `WorstFrameMs` rather than going through real diagnostics -
    /// what is under test is purely "does showing the readout zero the latch,
    /// and does hiding it leave the latch alone," which needs no measurement
    /// pipeline to check.
    #[test]
    fn toggling_off_and_on_resets_the_latch() {
        let mut app = test_app();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<WorstFrameMs>()
            .add_systems(Update, toggle_readout);

        let readout = app.world_mut().spawn((FpsText, Visibility::Visible)).id();
        app.world_mut().resource_mut::<WorstFrameMs>().0 = 500.0;

        // Off: whatever was last measured should still be there afterward -
        // hiding the readout is not the same event as starting a new session.
        press_key(&mut app, KeyCode::F3);
        advance(&mut app, 0.0);
        assert_eq!(
            *app.world().get::<Visibility>(readout).unwrap(),
            Visibility::Hidden
        );
        assert_eq!(
            app.world().resource::<WorstFrameMs>().0,
            500.0,
            "hiding the readout should not reset the latch"
        );

        // On again: this is the session boundary - a fresh window starts here.
        press_key(&mut app, KeyCode::F3);
        advance(&mut app, 0.0);
        assert_eq!(
            *app.world().get::<Visibility>(readout).unwrap(),
            Visibility::Visible
        );
        assert_eq!(
            app.world().resource::<WorstFrameMs>().0,
            0.0,
            "showing the readout again should start a fresh measurement window"
        );
    }
}
