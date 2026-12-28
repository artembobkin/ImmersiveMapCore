// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The eased follow of a bearing or a pitch toward a target, the constraints
//! they are held to, the shift that keeps the point under the cursor under
//! it through a zoom, and the decay of a pan's inertia.

use std::f64::consts::PI;

use map_geo::projection::{clamp_normalized_world_y, wrap_normalized_world_x};

use crate::flight::normalized_bearing;
use crate::presentation::{Presentation, SurfaceMode};
use crate::render_camera::RenderCamera;
use crate::settings::CameraSettings;
use crate::surface_scale::eye_distance_in_render_units;

/// The longest step a follow or an inertia takes at once, seconds: a frame after a stall does not jump.
pub const MAXIMUM_DELTA_TIME: f64 = 0.05;
/// How near its target a follow is snapped onto it, radians.
pub const SNAP_THRESHOLD: f64 = 0.0003;
/// The least a follow moves in a frame and still counts as moving, radians.
pub const PROGRESS_THRESHOLD: f64 = 0.00002;

pub fn clamped_delta_time(delta_time: f64) -> f64 {
    if !delta_time.is_finite() {
        return 0.0;
    }
    delta_time.max(0.0).min(MAXIMUM_DELTA_TIME)
}

/// The share of the way left after `delta_time` at a half life.
fn decay(delta_time: f64, half_life: f64) -> f64 {
    let half_life = if half_life.is_finite() { half_life } else { 0.001 }.max(0.001);
    (-std::f64::consts::LN_2 * delta_time / half_life).exp()
}

/// The turn from `current` to `target`, the short way around.
pub fn shortest_bearing_follow_delta(current: f64, target: f64) -> f64 {
    let two_pi = PI * 2.0;
    let delta = (target - current) % two_pi;
    if delta > PI {
        delta - two_pi
    } else if delta < -PI {
        delta + two_pi
    } else {
        delta
    }
}

/// A bearing brought into -pi (exclusive) to pi.
pub fn normalized_follow_bearing(bearing: f64) -> f64 {
    let two_pi = PI * 2.0;
    let value = bearing % two_pi;
    if value > PI {
        value - two_pi
    } else if value <= -PI {
        value + two_pi
    } else {
        value
    }
}

/// The turn a follow makes: the short way around on a map that turns
/// freely, and the way that does not cross the limit on one that does not.
pub fn bearing_follow_delta(current: f64, target: f64, maximum_absolute_bearing: f64) -> f64 {
    if !(maximum_absolute_bearing < PI) {
        return shortest_bearing_follow_delta(current, target);
    }
    normalized_follow_bearing(target) - normalized_follow_bearing(current)
}

pub fn stepped_bearing(current: f64, target: f64, delta_time: f64, half_life: f64, maximum_absolute_bearing: f64) -> f64 {
    current + bearing_follow_delta(current, target, maximum_absolute_bearing) * (1.0 - decay(delta_time, half_life))
}

pub fn bearing_should_snap(current: f64, target: f64) -> bool {
    shortest_bearing_follow_delta(current, target).abs() <= SNAP_THRESHOLD
}

/// Whether a bearing follow has stopped short of its target, held by a constraint.
pub fn bearing_is_stalled(current: f64, previous: f64, target: f64) -> bool {
    shortest_bearing_follow_delta(previous, current).abs() <= PROGRESS_THRESHOLD && shortest_bearing_follow_delta(current, target).abs() > SNAP_THRESHOLD
}

pub fn stepped_pitch(current: f64, target: f64, delta_time: f64, half_life: f64) -> f64 {
    target - (target - current) * decay(delta_time, half_life)
}

pub fn pitch_should_snap(current: f64, target: f64) -> bool {
    (target - current).abs() <= SNAP_THRESHOLD
}

pub fn pitch_is_stalled(current: f64, previous: f64, target: f64) -> bool {
    (current - previous).abs() <= PROGRESS_THRESHOLD && (target - current).abs() > SNAP_THRESHOLD
}

/// The bearing held within a limit either side of north, `None` for a map that turns freely.
pub fn constrained_bearing(bearing: f64, maximum_absolute_bearing: Option<f64>) -> f64 {
    let normalized = normalized_bearing(bearing);
    match maximum_absolute_bearing {
        None => normalized,
        Some(limit) => {
            let limit = limit.max(0.0).min(PI);
            normalized.max(-limit).min(limit)
        }
    }
}

/// The bearing limit on the globe: from the least at zoom 0 to the map's own at `unlock_zoom`.
pub fn globe_maximum_absolute_bearing(zoom: f64, minimum_absolute_bearing: f64, unlock_zoom: f64, maximum_absolute_bearing: Option<f64>) -> f64 {
    let ceiling = maximum_absolute_bearing.unwrap_or(PI).max(0.0).min(PI);
    let minimum = minimum_absolute_bearing.max(0.0).min(ceiling);
    let unlock_zoom = unlock_zoom.max(0.0);
    if !(unlock_zoom > f64::from_bits(1)) {
        return ceiling;
    }
    minimum + (ceiling - minimum) * (zoom / unlock_zoom).max(0.0).min(1.0)
}

/// The pitch held within the settings' range at a zoom.
pub fn constrained_pitch(pitch: f64, settings: &CameraSettings, zoom: f64) -> f64 {
    let maximum = settings.maximum_reachable_pitch(zoom).max(0.0);
    pitch.max(settings.minimum_pitch.max(0.0).min(maximum)).min(maximum)
}

/// What a zoom about a point of the screen is compensated from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoomAnchorInput<'a> {
    /// The point the zoom is about, in points from the viewport's top left.
    pub anchor_point: [f64; 2],
    pub viewport_size: [f64; 2],
    /// The view before the zoom, and after it with its centre still the old
    /// one. A zoom can also constrain the pitch and the bearing.
    pub before: &'a Presentation,
    pub after: &'a Presentation,
    /// How much of the compensation is applied, 1 for all of it.
    pub anchor_factor: f64,
    /// Where the point the camera looks at is drawn from the middle of
    /// the viewport, in points, x right and y down: a camera padding's
    /// offset, zero without one.
    pub center_offset: [f64; 2],
}

/// Where the ray through a point of the screen, `x` right and `y` up from
/// the point the camera looks at, meets the plane: from that point, in
/// normalized Mercator, x east and y south. `None` at the horizon and above it.
fn ground_offset(view: &Presentation, viewport_height: f64, x: f64, y: f64) -> Option<[f64; 2]> {
    let state = &view.camera_state;
    // In the camera's own axes the eye is at (0, -d sin(pitch), d cos(pitch)).
    let (sin_pitch, cos_pitch) = (state.pitch.sin(), state.pitch.cos());
    let ray_scale = 2.0 * (RenderCamera::VERTICAL_FOV_RADIANS / 2.0).tan() / viewport_height;
    let denominator = cos_pitch - y * ray_scale * sin_pitch;
    if !(denominator > 1e-6) {
        return None;
    }
    let scale = eye_distance_in_render_units(state.zoom) * ray_scale / (view.flat.render_map_size * denominator);
    if !scale.is_finite() {
        return None;
    }
    let (right, forward) = (x * cos_pitch * scale, y * scale);
    // Turned by the bearing, and north flipped to Mercator's south.
    let (sin, cos) = (state.bearing.sin(), state.bearing.cos());
    Some([right * cos - forward * sin, -right * sin - forward * cos])
}

/// The centre that keeps the world point under the anchor under it after a
/// zoom. On the plane the anchor's ray meets the ground exactly, under any
/// pitch. On the globe and through its morph `globe_center` finds the centre
/// by the projection the engine draws with, `None` for an anchor off the
/// globe. An anchor off the map leaves the centre where it is.
pub fn zoom_anchor_center(input: &ZoomAnchorInput<'_>, globe_center: impl FnOnce() -> Option<[f64; 2]>) -> [f64; 2] {
    let [width, height] = input.viewport_size;
    let (before, after) = (input.before, input.after);
    let center = before.camera_state.center_world_mercator;
    if !(width > 0.0) || !(height > 0.0) || !(input.anchor_factor > 0.0) || before.camera_state.zoom == after.camera_state.zoom {
        return center;
    }
    // From the point the camera looks at, the middle moved by the padding, y up.
    let x = input.anchor_point[0] - width * 0.5 - input.center_offset[0];
    let y = height * 0.5 + input.center_offset[1] - input.anchor_point[1];
    if !x.is_finite() || !y.is_finite() || (x == 0.0 && y == 0.0) {
        return center;
    }
    let shift = if before.surface_mode == SurfaceMode::Flat && after.surface_mode == SurfaceMode::Flat {
        let (Some(from), Some(to)) = (ground_offset(before, height, x, y), ground_offset(after, height, x, y)) else { return center };
        [from[0] - to[0], from[1] - to[1]]
    } else {
        let Some(target) = globe_center() else { return center };
        // The short way across the antimeridian.
        let dx = target[0] - center[0];
        [dx - dx.round(), target[1] - center[1]]
    };
    [wrap_normalized_world_x(center[0] + shift[0] * input.anchor_factor), clamp_normalized_world_y(center[1] + shift[1] * input.anchor_factor)]
}

fn speed(velocity: [f64; 2]) -> f64 {
    (velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt()
}

/// Whether a released pan is fast enough to carry on.
pub fn pan_inertia_should_start(velocity: [f64; 2], activation_velocity: f64) -> bool {
    speed(velocity) >= activation_velocity.max(0.0)
}

pub fn pan_inertia_should_stop(velocity: [f64; 2], stop_velocity: f64) -> bool {
    speed(velocity) <= stop_velocity.max(0.0)
}

/// The release velocity held to a limit, its direction kept.
pub fn pan_inertia_initial_velocity(velocity: [f64; 2], maximum_velocity: f64) -> [f64; 2] {
    let limit = maximum_velocity.max(0.0);
    let speed = speed(velocity);
    if !speed.is_finite() || !(speed > 0.0) || !(speed > limit) || !(limit > 0.0) {
        return velocity;
    }
    [velocity[0] * limit / speed, velocity[1] * limit / speed]
}

pub fn pan_inertia_decayed_velocity(velocity: [f64; 2], delta_time: f64, half_life: f64) -> [f64; 2] {
    let factor = decay(delta_time, half_life);
    [velocity[0] * factor, velocity[1] * factor]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::PresentationSettings;
    use crate::render_camera::CameraFrame;
    use crate::state::CameraState;

    #[test]
    fn a_follow_covers_half_the_way_in_a_half_life() {
        assert!((stepped_pitch(0.0, 1.0, 0.06, 0.06) - 0.5).abs() < 1e-12);
        assert!((stepped_bearing(0.0, 1.0, 0.06, 0.06, PI) - 0.5).abs() < 1e-12);
        assert!(pitch_should_snap(0.9998, 1.0) && !pitch_should_snap(0.99, 1.0));
        assert!(pitch_is_stalled(0.5, 0.5, 1.0) && !pitch_is_stalled(0.5, 0.4, 1.0));
        assert_eq!(clamped_delta_time(1.0), MAXIMUM_DELTA_TIME);
        assert_eq!(clamped_delta_time(f64::NAN), 0.0);
    }

    #[test]
    fn a_bearing_follows_the_short_way_unless_a_limit_stands_in_it() {
        assert!((shortest_bearing_follow_delta(3.0, -3.0) - (2.0 * PI - 6.0)).abs() < 1e-12);
        assert!(bearing_follow_delta(3.0, -3.0, PI) > 0.0, "freely, across south");
        assert!((bearing_follow_delta(3.0, -3.0, 3.1) + 6.0).abs() < 1e-12, "with a limit, back through north");
        assert_eq!(constrained_bearing(2.0, Some(1.0)), 1.0);
        assert!((constrained_bearing(2.0 * PI + 0.3, None) - 0.3).abs() < 1e-12);
        assert!((globe_maximum_absolute_bearing(2.0, 0.2, 4.0, None) - (0.2 + (PI - 0.2) * 0.5)).abs() < 1e-12);
        assert_eq!(globe_maximum_absolute_bearing(2.0, 0.2, 0.0, Some(1.0)), 1.0);
    }

    /// A view of the plane, or of the globe under zoom 5.
    fn view(center: [f64; 2], zoom: f64, bearing: f64, pitch: f64) -> Presentation {
        let settings = PresentationSettings { automatic_transition_start_zoom: 5.0, automatic_transition_span: 1.0, globe_radius_scale: 0.14, is_globe_enabled: true, air_handover_start: 0.3, air_handover_end: 0.8 };
        Presentation::resolve(&CameraState::new(center, zoom, bearing, pitch), &settings, None)
    }

    fn no_globe() -> Option<[f64; 2]> {
        panic!("the plane needs no search")
    }

    #[test]
    fn a_zoom_about_a_point_keeps_the_point_and_one_about_the_centre_keeps_the_centre() {
        let (before, after) = (view([0.5, 0.4], 12.0, 0.0, 0.0), view([0.5, 0.4], 12.5, 0.0, 0.0));
        let input = ZoomAnchorInput { anchor_point: [900.0, 300.0], viewport_size: [1200.0, 800.0], before: &before, after: &after, anchor_factor: 1.0, center_offset: [0.0, 0.0] };
        let moved = zoom_anchor_center(&input, no_globe);
        assert!(moved[0] > 0.5 && moved[1] < 0.4, "toward the anchor, east and north of the centre");
        assert_eq!(zoom_anchor_center(&ZoomAnchorInput { anchor_point: [600.0, 400.0], ..input }, no_globe), [0.5, 0.4]);
        assert_eq!(zoom_anchor_center(&ZoomAnchorInput { after: &before, ..input }, no_globe), [0.5, 0.4]);
        // With a padding the still point is the padded centre, not the viewport's middle.
        let padded = ZoomAnchorInput { anchor_point: [600.0, 300.0], center_offset: [0.0, -100.0], ..input };
        assert_eq!(zoom_anchor_center(&padded, no_globe), [0.5, 0.4]);
        assert_ne!(zoom_anchor_center(&ZoomAnchorInput { anchor_point: [600.0, 400.0], ..padded }, no_globe), [0.5, 0.4]);
    }

    /// Checked with the camera the frames draw with, not with the anchor's own ray.
    #[test]
    fn a_tilted_zoom_keeps_the_ground_point_through_a_pitch_clamp() {
        let size = [800.0, 600.0];
        let screen = |view: &Presentation, place: [f64; 2]| {
            let camera = CameraFrame::resolve(&view.camera_state, view.transition, size[0], size[1]).unwrap();
            let (center, map) = (view.camera_state.center_world_mercator, view.flat.render_map_size);
            let (x, y, m) = ((place[0] - center[0]) * map, (center[1] - place[1]) * map, camera.projection_view);
            let w = m[3] * x + m[7] * y + m[15];
            [((m[0] * x + m[4] * y + m[12]) / w + 1.0) * 0.5 * size[0], (1.0 - (m[1] * x + m[5] * y + m[13]) / w) * 0.5 * size[1]]
        };
        for (zooms, bearing, pitches) in [([15.3, 15.6], 0.0, [0.8, 0.8]), ([16.1, 15.7], 0.7, [1.1, 1.0]), ([15.8, 16.2], -1.3, [0.9, 0.9])] {
            let before = view([0.6, 0.31], zooms[0], bearing, pitches[0]);
            let place = [0.6 + 3e-6, 0.31 - 4e-6];
            let anchor_point = screen(&before, place);
            let after = view([0.6, 0.31], zooms[1], bearing, pitches[1]);
            let center = zoom_anchor_center(&ZoomAnchorInput { anchor_point, viewport_size: size, before: &before, after: &after, anchor_factor: 1.0, center_offset: [0.0, 0.0] }, no_globe);
            let moved = screen(&view(center, zooms[1], bearing, pitches[1]), place);
            assert!((moved[0] - anchor_point[0]).abs() < 1e-3 && (moved[1] - anchor_point[1]).abs() < 1e-3, "{anchor_point:?} {moved:?}");
        }
        // Above the horizon there is no ground to hold.
        let (before, after) = (view([0.6, 0.31], 17.0, 0.0, 1.35), view([0.6, 0.31], 18.0, 0.0, 1.35));
        assert_eq!(zoom_anchor_center(&ZoomAnchorInput { anchor_point: [650.0, 10.0], viewport_size: size, before: &before, after: &after, anchor_factor: 1.0, center_offset: [0.0, 0.0] }, no_globe), [0.6, 0.31]);
    }

    #[test]
    fn a_zoom_of_the_globe_goes_the_short_way_to_the_centre_found() {
        let (before, after) = (view([0.99, 0.4], 2.0, 0.0, 0.0), view([0.99, 0.4], 2.5, 0.0, 0.0));
        let input = ZoomAnchorInput { anchor_point: [900.0, 300.0], viewport_size: [1200.0, 800.0], before: &before, after: &after, anchor_factor: 0.5, center_offset: [0.0, 0.0] };
        let moved = zoom_anchor_center(&input, || Some([0.03, 0.38]));
        assert!((moved[0] - 0.01).abs() < 1e-12 && (moved[1] - 0.39).abs() < 1e-12, "{moved:?}");
        assert_eq!(zoom_anchor_center(&input, || None), [0.99, 0.4]);
    }

    #[test]
    fn a_pans_inertia_starts_fast_and_dies_by_its_half_life() {
        assert!(pan_inertia_should_start([400.0, 300.0], 450.0) && !pan_inertia_should_start([300.0, 300.0], 450.0));
        assert_eq!(pan_inertia_initial_velocity([6000.0, 8000.0], 7000.0), [4200.0, 5600.0]);
        assert_eq!(pan_inertia_initial_velocity([60.0, 80.0], 7000.0), [60.0, 80.0]);
        let decayed = pan_inertia_decayed_velocity([100.0, 0.0], 0.28, 0.28);
        assert!((decayed[0] - 50.0).abs() < 1e-9);
        assert!(pan_inertia_should_stop(decayed, 60.0));
    }
}
