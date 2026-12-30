// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Ported from `ProtomapsBasemapThemeTests`, `NightThemeTests`,
//! `BuildingExtrusionToggleTests`, `GlobeCapPaletteTests` and
//! `ImmersiveMapSettingsDefaultsTests` (the parts on the theme), with the
//! rules of the fingerprints and the theme's JSON form.

use map_style::style::default::{ProtomapsBasemapDefaultMapStyle, ProtomapsBasemapMapStyle, ProtomapsBasemapTheme};
use map_style::support::{RgbCurve, RgbaCurve};
use map_style::style::{AnyMapStyle, LabelFontWeight, MapStyle, VectorTileStyle};

mod support;
use support::{COUNTRY, STREETS};

/// The fingerprint keys the prepared tiles, so it is the same for two
/// themes that differ in colours alone, which the frame reads, and another
/// for one that bakes anything else into a tile.
#[test]
fn the_fingerprint_follows_what_a_tile_bakes_and_no_colour() {
    let day = support::day_theme();
    let recoloured = day
        .with_layers(|layers| layers.water = [1.0, 0.0, 1.0, 1.0].into())
        .with_labels(|labels| labels.country.fill_color = [1.0, 0.0, 1.0].into());
    let style = |theme: &ProtomapsBasemapTheme| ProtomapsBasemapDefaultMapStyle::new(theme.clone());
    assert_eq!(day.cache_fingerprint(), support::day_theme().cache_fingerprint());
    assert_eq!(recoloured.cache_fingerprint(), day.cache_fingerprint());
    assert_eq!(style(&recoloured).cache_fingerprint(), style(&day).cache_fingerprint());
    assert_eq!(style(&recoloured).palette().layout_fingerprint(), style(&day).palette().layout_fingerprint());
    let casing = day.road_metrics.draws_casing;
    let biomes = day.layers.biomes.maximum_tile_zoom;
    for baked in [
        day.with_road_metrics(|metrics| metrics.draws_casing = !casing),
        day.with_layers(|layers| layers.biomes.maximum_tile_zoom = biomes - 1),
        with_other_tones(&day),
    ] {
        assert_ne!(baked.cache_fingerprint(), day.cache_fingerprint());
        assert_ne!(style(&baked).cache_fingerprint(), style(&day).cache_fingerprint());
    }
    assert_eq!(LabelFontWeight::Bold.raw_value(), 0);
    assert_eq!(LabelFontWeight::Thin.raw_value(), 1);
}

/// A theme whose buildings take tones of their own where they had none, or
/// the other way: a tile bakes it.
fn with_other_tones(theme: &ProtomapsBasemapTheme) -> ProtomapsBasemapTheme {
    let mut other = theme.clone();
    other.features.building_tones = !other.features.building_tones;
    other
}

/// The night is its own palette over the day's tiles: past the country view
/// a dark land and water, light grey labels, the biomes sunk into the dark,
/// with the day's metrics and visibility. Past the tones of the buildings it
/// changes colours alone, which the frame reads, so with the day's tones the
/// tiles' identity is the day's.
#[test]
fn the_night_palette_is_dark_over_the_days_tiles() {
    let day = support::day_theme();
    let night = support::night_theme();
    let rgb = |curve: &RgbCurve| curve.value(STREETS);
    let rgba = |curve: &RgbaCurve| curve.value(STREETS);
    let mut in_the_days_tones = night.clone();
    in_the_days_tones.features.building_tones = day.features.building_tones;
    assert_eq!(in_the_days_tones.cache_fingerprint(), day.cache_fingerprint());
    assert!(rgba(&night.layers.land).iter().take(3).sum::<f32>() < 0.5);
    assert!(rgba(&night.layers.water)[1] < rgba(&day.layers.water)[1]);
    let (city, town) = (rgb(&night.labels.city.fill_color), rgb(&night.labels.town.fill_color));
    assert!(city[0] > 0.75, "Labels are light on the dark");
    assert!(city[0] < 0.9, "but never white, a lamp on a dark map");
    assert!(city[0] > town[0], "Graded as the day's greys");
    assert!(town[0] > rgb(&night.labels.district.fill_color)[0]);
    assert!(rgb(&night.labels.city.stroke_color)[0] < 0.1);
    let forest = rgba(&night.layers.biomes.temperate_broadleaf_forest);
    let desert = rgba(&night.layers.biomes.desert);
    assert!(forest[1] < rgba(&day.layers.biomes.temperate_broadleaf_forest)[1] * 0.5, "The biomes sink into the night");
    assert!(forest[1] - forest[0] > desert[1] - desert[0], "A forest stays a greener dark than a desert");
    assert_eq!(night.road_metrics, day.road_metrics, "The night changes colours, not the road metrics");
    let plate = night.route_shields.fallback.clone().unwrap();
    let plate_fill = rgb(&plate.fill_color);
    assert!(plate_fill[0] < 0.6, "A white plate is a grey one in the night");
    assert!(plate_fill[0] > 0.4);
    assert!(rgb(&plate.border_color)[0] < plate_fill[0], "The edge does not ring the plate");
    let food = rgb(&night.labels.poi_categories.food);
    assert!(food[0] < rgb(&day.labels.poi_categories.food)[0] * 0.6, "The POI plates are sunk too");
    assert!(food[0] > food[2] * 2.0, "and keep their hue");
    assert_eq!(plate.text_color, day.route_shields.fallback.clone().unwrap().text_color, "A dark number stays");
    let russian = |theme: &ProtomapsBasemapTheme| {
        theme.route_shields.rules.iter().find(|rule| rule.network == "ru:national").unwrap().appearance.clone().unwrap()
    };
    let russia = rgb(&russian(&night).fill_color);
    assert!(russia[0] < rgb(&russian(&day).fill_color)[0], "The red plate is a dark red");
    assert!(russia[0] > russia[1] * 3.0, "and still red");
    assert!(rgb(&russian(&night).text_color)[0] < 1.0, "The white number a shade under white");
    let networks = |theme: &ProtomapsBasemapTheme| theme.route_shields.rules.iter().map(|rule| rule.network.clone()).collect::<Vec<_>>();
    assert_eq!(networks(&night), networks(&day));
    assert_eq!(night.route_shields.minimum_tile_zoom, day.route_shields.minimum_tile_zoom);
    assert_eq!(night.label_visibility, day.label_visibility);
    assert_eq!(night.base_colors().map, night.layers.land, "What no tile paints follows the night's land");
}

/// The night is the map's, not the planet's, which its file says by the
/// stops of its colours: the day's up to where its globe starts to hand its
/// air over, the night's own from where it has.
#[test]
fn the_country_view_of_the_night_is_the_days() {
    let day = support::day_theme();
    let night = support::night_theme();
    let layers = |theme: &ProtomapsBasemapTheme| [theme.layers.land.clone(), theme.layers.water.clone(), theme.layers.ice.clone()];
    for (by_night, by_day) in layers(&night).iter().zip(&layers(&day)) {
        assert_eq!(by_night.stops().iter().map(|stop| stop.zoom).collect::<Vec<_>>(), [6.7, 6.9]);
        assert_eq!(by_night.value(6.7), by_day.value(6.7));
        assert_ne!(by_night.value(6.9), by_day.value(6.9));
    }
    assert_eq!(night.labels.city.fill_color.value(COUNTRY), day.labels.city.fill_color.value(COUNTRY));
    assert_eq!(night.base_colors().north_cap.value(COUNTRY), day.layers.water.value(COUNTRY), "The caps follow");
    assert_eq!(night.base_colors().south_cap.value(COUNTRY), day.layers.ice.value(COUNTRY));
}

/// The theme's extrusion switch is part of the theme, so it is
/// prepared-cache identity, and it is on by default.
#[test]
fn the_extrusion_switch_is_part_of_the_theme_fingerprint() {
    let with = support::day_theme();
    let without = with.with_features(|features| features.building_extrusion = false);
    assert_ne!(with.cache_fingerprint(), without.cache_fingerprint());
    assert!(with.features.building_extrusion, "Buildings rise unless asked not to");
}

/// The built-in style's base colours and polar caps are its theme's land,
/// water and ice: the same constants the tiles paint the ocean and
/// Antarctica with, so the caps continue the tiles seamlessly.
#[test]
fn the_base_colours_are_the_themes_land_water_and_ice() {
    let theme = support::day_theme();
    let base = ProtomapsBasemapDefaultMapStyle::new(theme.clone()).base_colors();
    assert_eq!(base.map, theme.layers.land);
    assert_eq!(base.north_cap, theme.layers.water);
    assert_eq!(base.south_cap, theme.layers.ice);
}

/// The built-in map style knows its theme, and the night spells as its own
/// map style.
#[test]
fn the_map_style_hands_back_its_theme() {
    let night = AnyMapStyle::new(&ProtomapsBasemapMapStyle::new(support::night_theme()));
    assert_eq!(night.basemap_theme(), Some(&support::night_theme()));
    assert_ne!(night, AnyMapStyle::new(&ProtomapsBasemapMapStyle::new(support::day_theme())));
    assert_eq!(ProtomapsBasemapMapStyle::new(support::night_theme()).schema().cache_fingerprint(), 5);
}

/// The theme round-trips through JSON under the engine's property names,
/// and a partial object fills the rest from the defaults.
#[test]
fn the_theme_reads_and_writes_json() {
    let night = support::night_theme();
    let json = serde_json::to_value(&night).unwrap();
    assert!(json.get("labelVisibility").is_some());
    assert!(json["roadMetrics"].get("symbolWidthPoints").is_some());
    assert!(json["layers"]["overviewRoads"].get("majorWidthPoints").is_some());
    assert_eq!(json["labels"]["city"]["weight"], "bold");
    assert_eq!(json["routeShields"]["rules"][18]["appearance"]["shape"], "escutcheon");
    let back: ProtomapsBasemapTheme = serde_json::from_value(json).unwrap();
    assert_eq!(back, night);
    assert_eq!(back.cache_fingerprint(), night.cache_fingerprint());

    // A theme is whole: one that leaves a value out is refused, with nothing to fill it in from.
    let partial = serde_json::from_str::<ProtomapsBasemapTheme>(
        r#"{"layers": {"water": [0.2, 0.4, 0.8, 1]}, "labelOpacity": {"pois": {"14": 0.6, "16": 1}}}"#,
    );
    assert!(partial.is_err());
}
