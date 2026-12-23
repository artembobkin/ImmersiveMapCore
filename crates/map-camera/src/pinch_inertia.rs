// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The zoom a pinch leaves behind as the fingers lift (the Swift
//! `PinchZoomInertia`): the map goes on zooming and slows to a stop, as it
//! glides on after a drag.
//!
//! The fingers are taken to glide on apart at the speed they had, slowing
//! by the half life of the pan's inertia, and the map zooms as that glide
//! spreads them: by the logarithm of how many times further apart they get.
//! A pinch that closed zooms out by as much. So the same settings
//! (`PanInertiaConfiguration`, in points a second) say when a lift is fast
//! enough, how long the glide lasts and where it stops, for the drag and
//! the pinch alike.

use crate::follow::{clamped_delta_time, pan_inertia_decayed_velocity};
use crate::pan_inertia::PanInertiaConfiguration;

/// One frame of the glide: the zoom levels it adds, negative for a pinch that closed, and whether it carries on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinchInertiaStep {
    pub zoom_delta: f64,
    pub is_active: bool,
}

/// The glide's state, while there is one.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Glide {
    /// How fast the fingers part now, in points a second, never negative.
    spread_speed: f64,
    /// How far apart the fingers are taken to be now, in points.
    finger_distance: f64,
    /// 1 for a pinch that opened, -1 for one that closed.
    direction: f64,
    last_tick_time: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinchInertia {
    configuration: PanInertiaConfiguration,
    glide: Option<Glide>,
}

impl PinchInertia {
    pub fn new(configuration: PanInertiaConfiguration) -> PinchInertia {
        PinchInertia { configuration, glide: None }
    }

    pub fn is_active(&self) -> bool {
        self.glide.is_some()
    }

    /// New settings; turned off, a running glide stops. Whether it still runs.
    pub fn update_configuration(&mut self, configuration: PanInertiaConfiguration) -> bool {
        self.configuration = configuration;
        if !configuration.is_enabled {
            self.cancel();
        }
        self.is_active()
    }

    /// The fingers lifted `finger_distance` points apart at `now`, seconds,
    /// parting at `spread_velocity` points a second (closing when negative).
    /// False when that is too slow or the inertia is off.
    pub fn start(&mut self, spread_velocity: f64, finger_distance: f64, now: f64) -> bool {
        let speed = spread_velocity.abs();
        let configuration = &self.configuration;
        let starts = configuration.is_enabled && speed.is_finite() && finger_distance.is_finite() && finger_distance > 0.0 && speed >= configuration.activation_velocity;
        let limit = configuration.maximum_initial_velocity;
        self.glide = starts.then_some(Glide {
            spread_speed: if limit > 0.0 { speed.min(limit) } else { speed },
            finger_distance,
            direction: if spread_velocity < 0.0 { -1.0 } else { 1.0 },
            last_tick_time: now,
        });
        starts
    }

    /// The step to `now`: the zoom of the glide since the last tick, and its speed decayed over it.
    pub fn advance(&mut self, now: f64) -> PinchInertiaStep {
        let Some(glide) = &mut self.glide else {
            return PinchInertiaStep { zoom_delta: 0.0, is_active: false };
        };
        let delta_time = clamped_delta_time(now - glide.last_tick_time);
        glide.last_tick_time = now;
        if !(delta_time > 0.0) {
            return PinchInertiaStep { zoom_delta: 0.0, is_active: true };
        }
        let spread = glide.finger_distance + glide.spread_speed * delta_time;
        let zoom_delta = glide.direction * (spread / glide.finger_distance).log2();
        glide.finger_distance = spread;
        glide.spread_speed = pan_inertia_decayed_velocity([glide.spread_speed, 0.0], delta_time, self.configuration.half_life)[0];
        if glide.spread_speed <= self.configuration.stop_velocity {
            self.cancel();
        }
        PinchInertiaStep { zoom_delta, is_active: self.is_active() }
    }

    pub fn cancel(&mut self) {
        self.glide = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inertia() -> PinchInertia {
        PinchInertia::new(PanInertiaConfiguration::new(true, 0.28, 450.0, 60.0, 7000.0))
    }

    /// The zoom of a whole glide, in frames of a sixtieth.
    fn whole(spread_velocity: f64) -> f64 {
        let mut inertia = inertia();
        assert!(inertia.start(spread_velocity, 200.0, 0.0));
        let (mut zoom, mut frame) = (0.0, 0);
        while inertia.is_active() {
            frame += 1;
            zoom += inertia.advance(f64::from(frame) / 60.0).zoom_delta;
            assert!(frame < 600, "the glide ends");
        }
        zoom
    }

    #[test]
    fn a_fast_lift_zooms_on_and_a_closing_one_zooms_out_by_as_much() {
        assert!(whole(1000.0) > 0.5);
        assert!((whole(1000.0) + whole(-1000.0)).abs() < 1e-12);
        assert!(whole(2000.0) > whole(1000.0));
    }

    #[test]
    fn the_first_step_is_the_fingers_glide_and_a_gap_is_capped() {
        let mut inertia = inertia();
        inertia.start(1000.0, 200.0, 0.0);
        assert!((inertia.advance(0.02).zoom_delta - (220.0f64 / 200.0).log2()).abs() < 1e-12);
        inertia.start(1000.0, 200.0, 0.0);
        assert!((inertia.advance(5.0).zoom_delta - (250.0f64 / 200.0).log2()).abs() < 1e-12);
    }

    #[test]
    fn a_slow_lift_an_unknown_distance_or_the_inertia_off_starts_nothing() {
        let mut inertia = inertia();
        assert!(!inertia.start(300.0, 200.0, 0.0));
        assert!(!inertia.start(1000.0, 0.0, 0.0));
        assert!(!inertia.start(f64::NAN, 200.0, 0.0));
        assert!(inertia.start(1000.0, 200.0, 0.0));
        assert!(!inertia.update_configuration(PanInertiaConfiguration::new(false, 0.28, 450.0, 60.0, 7000.0)));
        assert!(!inertia.start(1000.0, 200.0, 0.0));
        assert_eq!(inertia.advance(1.0), PinchInertiaStep { zoom_delta: 0.0, is_active: false });
    }
}
