// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

use map_camera::flight::CameraFlightAnimator;
use map_camera::{CameraFrame, CameraState};

#[test]
fn zoom_has_the_same_relative_speed_across_integer_levels() {
    let span = |zoom: f64| {
        let state = CameraState { zoom, ..CameraState::default() };
        CameraFrame::resolve(&state, 1.0, 4.0, 3.0).unwrap().eye[2] / zoom.floor().exp2()
    };
    let step = 1.93 / 60.0;
    for level in 1..20 {
        let z = f64::from(level);
        assert!((span(z - step) / span(z) - step.exp2()).abs() < 1e-12);
        assert!((span(z) / span(z + step) - step.exp2()).abs() < 1e-12);
    }
}

#[test]
fn a_single_clock_carries_velocity_through_a_right_angle() {
    let mut flight = CameraFlightAnimator::default();
    let start = CameraState::new([0.4, 0.5], 9.0, -0.2, 0.0);
    let corner = CameraState::new([0.5, 0.5], 10.0, 0.0, 0.1);
    let end = CameraState::new([0.5, 0.2], 13.0, 0.6, 0.4);
    assert!(flight.start_passing_through(start, end, 4.0, &[(1.0, corner)], 100.0));
    let dt = 1e-5;
    let a = flight.advance(101.0 - dt).unwrap().camera_state;
    let b = flight.advance(101.0).unwrap().camera_state;
    let c = flight.advance(101.0 + dt).unwrap().camera_state;
    assert_eq!(b, corner);
    let values = |p: CameraState| [p.center_world_mercator[0], p.center_world_mercator[1], p.zoom, p.bearing, p.pitch];
    for (i, speed) in [0.05, -0.05, 1.0, 0.2, 0.1].into_iter().enumerate() {
        assert!(((values(b)[i] - values(a)[i]) / dt - speed).abs() < 2e-5);
        assert!(((values(c)[i] - values(b)[i]) / dt - speed).abs() < 2e-5);
    }
    assert_eq!(flight.advance(104.2).unwrap().camera_state, end);
    assert!(!flight.is_active());
}

#[test]
fn a_closed_flight_crosses_the_date_line_and_skips_invalid_keys() {
    let mut flight = CameraFlightAnimator::default();
    let start = CameraState::new([0.99, 0.5], 8.0, -0.3, 0.0);
    let middle = CameraState::new([0.01, 0.5], 14.0, 0.3, 0.0);
    let points = [(0.0, middle), (1.0, middle), (1.0, start), (0.5, start), (f64::NAN, start), (2.0, middle)];
    assert!(flight.start_passing_through(start, start, 2.0, &points, 0.0));
    for i in 0..=120 {
        let p = flight.advance(f64::from(i) / 60.0).unwrap().camera_state;
        assert!((p.center_world_mercator[0] - 0.5).abs() > 0.489);
        assert!((8.0..=14.0).contains(&p.zoom));
        if i == 60 { assert_eq!(p.zoom, 14.0); }
    }
    assert!(!flight.is_active());
    assert!(flight.start_passing_through(start, start, 2.0, &points, 0.0));
    flight.cancel();
    assert!(flight.advance(1.0).is_none());
}
