// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Cubic Hermite interpolation in elapsed seconds, matching the Swift camera.
//! Unwrap longitude and bearing once and share each tangent across both legs.

use crate::flight::{normalized_bearing, shortest_bearing_delta, shortest_wrapped_world_delta};
use crate::CameraState;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FlightSpline(Vec<Knot>);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Knot {
    time: f64,
    // Mercator x, y, bearing, pitch, zoom.
    value: [f64; 5],
    rate: [f64; 5],
}

impl FlightSpline {
    pub(crate) fn new(start: CameraState, target: CameraState, duration: f64, points: &[(f64, CameraState)]) -> Option<Self> {
        if !duration.is_finite() || duration <= 0.0 {
            return None;
        }
        let mut knots = Vec::with_capacity(points.len() + 2);
        let mut last_time = 0.0;
        let mut previous = start;
        let mut x = start.center_world_mercator[0];
        let mut bearing = start.bearing;
        let mut push = |time, state: CameraState| {
            x += shortest_wrapped_world_delta(previous.center_world_mercator[0], state.center_world_mercator[0]);
            bearing += shortest_bearing_delta(previous.bearing, state.bearing);
            knots.push(Knot { time, value: [x, state.center_world_mercator[1], bearing, state.pitch, state.zoom], rate: [0.0; 5] });
            previous = state;
        };
        push(0.0, start);
        for &(time, state) in points {
            let [x, y] = state.center_world_mercator;
            if time > last_time && time < duration && [x, y, state.zoom, state.bearing, state.pitch].iter().all(|v| v.is_finite()) {
                push(time, state);
                last_time = time;
            }
        }
        if last_time == 0.0 {
            return None;
        }
        push(duration, target);
        for i in 1..knots.len() - 1 {
            let (a, b, c) = (knots[i - 1], knots[i], knots[i + 1]);
            let left = |j: usize| (b.value[j] - a.value[j]) / (b.time - a.time);
            let right = |j: usize| (c.value[j] - b.value[j]) / (c.time - b.time);
            // Bisect a turn using both speeds so a short leg limits the tangent.
            let u = left(0).hypot(left(1));
            let v = right(0).hypot(right(1));
            if u > 0.0 && v > 0.0 {
                for (j, rate) in knots[i].rate.iter_mut().enumerate().take(2) {
                    *rate = (left(j) / u + right(j) / v) / (1.0 / u + 1.0 / v);
                }
            }
            // Only a scalar that reverses or holds has to stop.
            for (j, rate) in knots[i].rate.iter_mut().enumerate().skip(2) {
                if left(j) * right(j) > 0.0 {
                    *rate = 2.0 / (1.0 / left(j) + 1.0 / right(j));
                }
            }
        }
        Some(Self(knots))
    }

    pub(crate) fn state_at(&self, time: f64) -> CameraState {
        let i = self.0.partition_point(|k| k.time <= time).clamp(1, self.0.len() - 1);
        let (a, b) = (&self.0[i - 1], &self.0[i]);
        let dt = b.time - a.time;
        let t = ((time - a.time) / dt).clamp(0.0, 1.0);
        let blend = t * t * (3.0 - 2.0 * t);
        let outgoing = dt * t * (1.0 - t) * (1.0 - t);
        let incoming = -dt * t * t * (1.0 - t);
        let sample = |j: usize| a.value[j] + (b.value[j] - a.value[j]) * blend + a.rate[j] * outgoing + b.rate[j] * incoming;
        CameraState::new([sample(0), sample(1)], sample(4), normalized_bearing(sample(2)), sample(3))
    }
}
