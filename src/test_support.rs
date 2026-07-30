//! Shared setup for headless tests.
//!
//! Tests must run without a GPU, window or audio device, so they use
//! `MinimalPlugins` rather than `DefaultPlugins`. That gives a task pool, a
//! frame counter and a `Time` resource - enough for any system that is not
//! actually drawing something.
//!
//! Time is advanced explicitly rather than left to the wall clock. A test that
//! depends on how long it happened to take is a test that fails on a slow
//! machine.

#![cfg(test)]

use bevy::prelude::*;
use bevy::time::{Real, TimeUpdateStrategy, Virtual};
use std::time::Duration;

/// An `App` with the minimum needed to run systems and observers.
///
/// `MinimalPlugins` rather than `DefaultPlugins`: a task pool, a frame counter
/// and a clock, with no renderer, window or audio device to require a GPU.
///
/// Deliberately does not run `Startup`: a caller may still want to add plugins
/// or systems (see `advance`, which is where `Startup` actually first fires).
/// Registering `WeaponsPlugin` after `test_app()` returned used to be too
/// late - `Startup` had already come and gone - which made plugin
/// registration itself untestable.
pub fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);

    // Virtual time clamps a single frame to `max_delta` - 250ms by default - so
    // that one stalled frame cannot make the simulation leap. Tests deliberately
    // jump whole seconds at a time (a 2.2s reload, a 60s corpse lifetime), and
    // with the clamp in place those advances would silently arrive short and the
    // test would fail for a reason that has nothing to do with what it asserts.
    // `Duration::MAX` is what Bevy's own docs on `set_max_delta` point to for
    // disabling the clamp outright, rather than picking some other large but
    // finite stand-in.
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(Duration::MAX);

    app
}

/// Marks that the warm-up frame in `advance` has already run for this `App`.
///
/// A resource rather than a `static` or `thread_local`: tests run in parallel
/// on separate threads, each with their own `App`, and must not share state.
#[derive(Resource)]
struct WarmedUp;

/// Advances the clock by `secs` and runs exactly one update.
///
/// `TimeUpdateStrategy::ManualDuration` is the hook Bevy provides for this:
/// `time_system` runs in `First` on every update and would otherwise overwrite
/// `Time` from the real clock, so setting the delta directly on `Time` before
/// calling `update` does not survive the frame it was set for. Driving the
/// strategy instead means the delta a system reads is exactly this value, and
/// a test cannot fail because the machine running it was busy.
///
/// The first call also primes `Time<Real>` with a baseline instant before
/// doing anything else. `Time<Real>::update_with_duration` derives delta from
/// the gap since the previous update, and with no previous update recorded it
/// only records `now` as that baseline rather than reporting a delta at all -
/// so with no priming, the very first update of any `App` reports a zero
/// delta however the clock is driven, and every test would silently lose its
/// opening step. The priming writes straight to the resource rather than
/// running a real update to get there, because a real update also runs every
/// other schedule, including `Startup` and any `Update` systems a caller
/// already registered - exactly the frame this needs to not spend. Doing it
/// lazily here rather than inside `test_app` is what lets `Startup` run after
/// a caller has finished adding plugins and systems, rather than before.
pub fn advance(app: &mut App, secs: f32) {
    if !app.world().contains_resource::<WarmedUp>() {
        app.insert_resource(WarmedUp);
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .update_with_duration(Duration::ZERO);
    }

    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        Duration::from_secs_f32(secs),
    ));
    app.update();
}

/// Presses `key` for exactly one simulated frame, correctly forming a
/// `just_pressed` edge rather than a permanent hold.
///
/// `ButtonInput::press` only sets `just_pressed` on the transition into the
/// pressed state - under `MinimalPlugins` there is no input system running in
/// `PreUpdate` to clear that flag automatically each frame, so left alone it
/// would stay true forever and a system gated on `just_pressed` would act
/// once and then never again. Callers that need a *second* press must clear
/// and release first: `clear()` is the manual stand-in for the per-frame reset
/// a real input system would give them, and `release` is what makes the next
/// `press` a genuine edge (`pressed` has to go false before `press` will set
/// `just_pressed` true again) rather than a no-op repeat of this one.
pub fn press_key(app: &mut App, key: KeyCode) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.clear();
    keys.release(key);
    keys.press(key);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Ticks(u32);

    fn count(mut ticks: ResMut<Ticks>) {
        ticks.0 += 1;
    }

    #[test]
    fn advance_runs_exactly_one_update() {
        let mut app = test_app();
        app.init_resource::<Ticks>().add_systems(Update, count);

        advance(&mut app, 0.1);
        advance(&mut app, 0.1);

        assert_eq!(app.world().resource::<Ticks>().0, 2);
    }

    #[test]
    fn advance_sets_the_delta_exactly() {
        let mut app = test_app();
        advance(&mut app, 0.25);

        assert_eq!(app.world().resource::<Time>().delta_secs(), 0.25);
    }

    #[test]
    fn advance_is_not_clamped_by_virtual_times_max_delta() {
        // Guards the `set_max_delta` call in `test_app`. Without it this
        // arrives as 0.25s - the default clamp - and every later test that
        // waits out a multi-second timer fails for a non-obvious reason.
        let mut app = test_app();
        advance(&mut app, 5.0);

        assert_eq!(app.world().resource::<Time>().delta_secs(), 5.0);
    }

    #[test]
    fn the_warm_up_frame_is_not_charged_to_elapsed_time() {
        // `advance` burns one warm-up update to give `Time<Real>` a baseline,
        // because the first update always reports a zero delta. That frame is
        // stepped by zero, so a test's elapsed time is exactly the sum of its
        // own advances - which is what makes timer assertions predictable.
        let mut app = test_app();
        advance(&mut app, 0.25);

        assert_eq!(app.world().resource::<Time>().elapsed_secs(), 0.25);
    }

    #[test]
    fn startup_does_not_run_until_the_first_advance() {
        // The property Phase 3 depends on: moving a spawn from `Startup` to
        // `OnEnter(GameState::Playing)` needs a registration window that is
        // still open when `test_app` returns, or there is no way to add that
        // state and its systems before `Startup` has already fired.
        #[derive(Resource)]
        struct StartupRan;

        let mut app = test_app();
        app.add_systems(Startup, |mut commands: Commands| {
            commands.insert_resource(StartupRan);
        });

        assert!(
            !app.world().contains_resource::<StartupRan>(),
            "Startup should not have run yet - test_app must leave room to register systems first"
        );

        advance(&mut app, 0.0);

        assert!(
            app.world().contains_resource::<StartupRan>(),
            "the first advance should run Startup"
        );
    }
}
