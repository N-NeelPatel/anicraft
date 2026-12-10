//! Main window place, size and chrome state remembered between sessions (#862).

use egui::{Rect, ViewportInfo};

use crate::app::App;
use crate::platform;
use crate::prefs::Prefs;

/// Default inner size when nothing is remembered (`main.rs` used this before #862).
pub const DEFAULT_INNER: [f32; 2] = [1600.0, 940.0];
pub const MIN_INNER: [f32; 2] = [960.0, 600.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pos: Option<[f32; 2]>,
    size: [f32; 2],
    maximized: bool,
    fullscreen: bool,
}

fn points_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
}

/// Viewport rectangles arrive in interface zoom–scaled points; store native-logical values.
fn unscale_xy([x, y]: [f32; 2], scale: f32) -> [f32; 2] {
    let s = points_scale(scale);
    [x / s, y / s]
}

fn rect_size(rect: Rect, scale: f32) -> [f32; 2] {
    let [w, h] = unscale_xy([rect.width(), rect.height()], scale);
    [w.round(), h.round()]
}

fn rect_origin(rect: Rect, scale: f32) -> [f32; 2] {
    let [x, y] = unscale_xy([rect.min.x, rect.min.y], scale);
    [x.round(), y.round()]
}

/// Builds the root viewport from saved preferences (defaults when nothing usable is stored).
pub fn viewport_from_prefs(prefs: &Prefs, title: impl Into<String>) -> egui::ViewportBuilder {
    let size = prefs.main_window_size.unwrap_or(DEFAULT_INNER);
    let mut b = egui::ViewportBuilder::default().with_title(title.into()).with_inner_size(size).with_min_inner_size(MIN_INNER);
    if let Some(pos) = prefs.main_window_pos
        && platform::window_positions()
        && let Some(at) = platform::usable_position(pos, None)
    {
        b = b.with_position(at);
    }
    if prefs.main_window_fullscreen {
        b = b.with_fullscreen(true);
    } else if prefs.main_window_maximized {
        b = b.with_maximized(true);
    }
    b
}

/// Reads the main window from viewport info. `None` when minimized or the size is unknown.
///
/// While maximized or fullscreen, `normal_pos` and `normal_size` are kept as the remembered
/// normal window geometry (not the chrome-expanded rectangle).
///
/// `screen_rect` is the fallback content size when `inner_rect` is missing (Wayland).
pub fn snapshot_from_viewport(
    vp: &ViewportInfo,
    screen_rect: Option<Rect>,
    keep_pos: bool,
    normal_pos: Option<[f32; 2]>,
    normal_size: Option<[f32; 2]>,
    interface_zoom: f32,
) -> Option<Snapshot> {
    if vp.minimized == Some(true) {
        return None;
    }
    let scale = points_scale(interface_zoom);
    let maximized = vp.maximized.unwrap_or(false);
    let fullscreen = vp.fullscreen.unwrap_or(false);
    if maximized || fullscreen {
        return Some(Snapshot { pos: normal_pos, size: normal_size.unwrap_or(DEFAULT_INNER), maximized, fullscreen });
    }
    let content = vp.inner_rect.or(screen_rect)?;
    if content.width() <= 0.0 || content.height() <= 0.0 {
        return None;
    }
    let size = rect_size(content, scale);
    let pos = if keep_pos {
        vp.outer_rect.or(screen_rect).map(|r| rect_origin(r, scale))
    } else {
        normal_pos
    };
    Some(Snapshot { pos, size, maximized: false, fullscreen: false })
}

/// Writes a snapshot into preferences when it differs from what is already stored (memory only).
pub fn apply_snapshot(prefs: &mut Prefs, snap: Snapshot) -> bool {
    let same = prefs.main_window_pos == snap.pos
        && prefs.main_window_size == Some(snap.size)
        && prefs.main_window_maximized == snap.maximized
        && prefs.main_window_fullscreen == snap.fullscreen;
    if same {
        return false;
    }
    prefs.main_window_pos = snap.pos;
    prefs.main_window_size = Some(snap.size);
    prefs.main_window_maximized = snap.maximized;
    prefs.main_window_fullscreen = snap.fullscreen;
    true
}

/// Updates the in-memory snapshot each frame; prefs are written on exit (`remember_cached`).
pub fn remember(app: &mut App, ctx: &egui::Context) {
    if app.shot.is_some() {
        return;
    }
    let keep_pos = platform::window_positions();
    let normal_pos = app.prefs.main_window_pos;
    let normal_size = app.prefs.main_window_size;
    let zoom = ctx.zoom_factor();
    let Some(snap) = ctx.input(|i| snapshot_from_viewport(i.viewport(), i.raw.screen_rect, keep_pos, normal_pos, normal_size, zoom)) else { return };
    if app.main_window_snap == Some(snap) {
        return;
    }
    app.main_window_snap = Some(snap);
    apply_snapshot(&mut app.prefs, snap);
}

/// When AniCraft quits: persist the main window state (not in screenshot runs).
pub fn remember_cached(app: &mut App) {
    if app.shot.is_some() {
        return;
    }
    let Some(snap) = app.main_window_snap else { return };
    apply_snapshot(&mut app.prefs, snap);
    if let Err(e) = app.prefs.save() {
        app.status_err(tr!("Could not save preferences: {e}", e = e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect, Vec2};

    fn vp(inner: [f32; 2], outer_min: [f32; 2], maximized: Option<bool>, fullscreen: Option<bool>, minimized: Option<bool>) -> ViewportInfo {
        ViewportInfo {
            inner_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(inner[0], inner[1]))),
            outer_rect: Some(Rect::from_min_size(Pos2::new(outer_min[0], outer_min[1]), Vec2::new(inner[0], inner[1]))),
            maximized,
            fullscreen,
            minimized,
            ..Default::default()
        }
    }

    #[test]
    fn prefs_round_trip_main_window_fields() {
        let json = r#"{"main_window_pos": [40.0, 32.0], "main_window_size": [1280.0, 800.0], "main_window_maximized": true, "main_window_fullscreen": false}"#;
        let p = Prefs::from_json(json);
        assert_eq!(p.main_window_pos, Some([40.0, 32.0]));
        assert_eq!(p.main_window_size, Some([1280.0, 800.0]));
        assert!(p.main_window_maximized);
        assert!(!p.main_window_fullscreen);
        let back = Prefs::from_json(&serde_json::to_string(&p).unwrap());
        assert_eq!(back.main_window_pos, p.main_window_pos);
        assert_eq!(back.main_window_size, p.main_window_size);
        assert_eq!(back.main_window_maximized, p.main_window_maximized);
        assert_eq!(back.main_window_fullscreen, p.main_window_fullscreen);
    }

    #[test]
    fn corrupt_and_off_screen_prefs_are_dropped() {
        assert_eq!(Prefs::from_json(r#"{"main_window_pos": [1e9, 0]}"#).main_window_pos, None);
        assert_eq!(Prefs::from_json(r#"{"main_window_size": [100.0, 100.0]}"#).main_window_size, None, "below minimum inner size");
        assert_eq!(Prefs::from_json(r#"{"main_window_size": [NaN, 800.0]}"#).main_window_size, None);
    }

    #[test]
    fn launch_applies_normal_geometry_before_maximized() {
        let p = Prefs {
            main_window_size: Some([1200.0, 700.0]),
            main_window_pos: Some([80.0, 60.0]),
            main_window_maximized: true,
            ..Default::default()
        };
        let b = viewport_from_prefs(&p, "AniCraft");
        assert_eq!(b.inner_size, Some(Vec2::new(1200.0, 700.0)));
        if platform::window_positions() {
            assert_eq!(b.position, Some(Pos2::new(80.0, 60.0)));
        } else {
            assert!(b.position.is_none());
        }
        assert_eq!(b.maximized, Some(true));
    }

    #[test]
    fn launch_applies_normal_geometry_before_fullscreen() {
        let p = Prefs { main_window_size: Some([1100.0, 650.0]), main_window_fullscreen: true, ..Default::default() };
        let b = viewport_from_prefs(&p, "AniCraft");
        assert_eq!(b.inner_size, Some(Vec2::new(1100.0, 650.0)));
        assert_eq!(b.fullscreen, Some(true));
    }

    #[test]
    fn launch_falls_back_when_place_is_off_screen() {
        let p = Prefs { main_window_size: Some([1200.0, 700.0]), main_window_pos: Some([90_000.0, 0.0]), ..Default::default() };
        let b = viewport_from_prefs(&p, "AniCraft");
        assert_eq!(b.inner_size, Some(Vec2::new(1200.0, 700.0)));
        assert!(b.position.is_none());
    }

    #[test]
    fn snapshot_unscales_by_interface_zoom() {
        let snap = snapshot_from_viewport(&vp([1280.0, 752.0], [40.0, 24.0], Some(false), Some(false), None), None, true, None, None, 0.8).unwrap();
        assert_eq!(snap.size, [1600.0, 940.0]);
        assert_eq!(snap.pos, Some([50.0, 30.0]));
    }

    #[test]
    fn snapshot_uses_screen_rect_when_inner_is_missing() {
        let vp = ViewportInfo { maximized: Some(false), fullscreen: Some(false), ..Default::default() };
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0));
        let snap = snapshot_from_viewport(&vp, Some(screen), false, None, None, 1.0).unwrap();
        assert_eq!(snap.size, [1400.0, 900.0]);
        assert_eq!(snap.pos, None);
    }

    #[test]
    fn snapshot_skips_minimized() {
        let vp = ViewportInfo { minimized: Some(true), ..Default::default() };
        assert!(snapshot_from_viewport(&vp, None, true, None, None, 1.0).is_none());
    }

    #[test]
    fn maximized_viewport_keeps_prior_normal_size() {
        let snap = snapshot_from_viewport(
            &vp([1920.0, 1080.0], [0.0, 0.0], Some(true), Some(false), None),
            None,
            true,
            Some([40.0, 30.0]),
            Some([1280.0, 800.0]),
            1.0,
        )
        .unwrap();
        assert_eq!(snap.size, [1280.0, 800.0]);
        assert_eq!(snap.pos, Some([40.0, 30.0]));
        assert!(snap.maximized);
    }

    #[test]
    fn fullscreen_viewport_keeps_prior_normal_place() {
        let snap = snapshot_from_viewport(
            &vp([2560.0, 1440.0], [0.0, 0.0], Some(false), Some(true), None),
            None,
            true,
            Some([12.0, 8.0]),
            Some([1000.0, 640.0]),
            1.0,
        )
        .unwrap();
        assert!(snap.fullscreen);
        assert_eq!(snap.pos, Some([12.0, 8.0]));
        assert_eq!(snap.size, [1000.0, 640.0]);
    }

    #[test]
    fn snapshot_keeps_prior_pos_on_wayland() {
        let snap = snapshot_from_viewport(&vp([1400.0, 900.0], [0.0, 0.0], Some(false), Some(false), None), None, false, Some([12.0, 8.0]), Some([1200.0, 700.0]), 1.0).unwrap();
        assert_eq!(snap.pos, Some([12.0, 8.0]));
    }

    #[test]
    fn snapshot_reads_outer_place_when_positions_are_known() {
        let snap = snapshot_from_viewport(&vp([1400.0, 900.0], [50.0, 40.0], Some(false), Some(false), None), None, true, None, None, 1.0).unwrap();
        assert_eq!(snap.pos, Some([50.0, 40.0]));
        assert_eq!(snap.size, [1400.0, 900.0]);
    }

    #[test]
    fn apply_snapshot_detects_changes() {
        let mut p = Prefs::default();
        let snap = Snapshot { pos: Some([1.0, 2.0]), size: [1000.0, 640.0], maximized: false, fullscreen: false };
        assert!(apply_snapshot(&mut p, snap));
        assert!(!apply_snapshot(&mut p, snap));
    }
}