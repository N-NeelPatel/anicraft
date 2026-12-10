//! Main window place, size and chrome state remembered between sessions (#862).

use egui::ViewportInfo;

use crate::app::App;
use crate::platform;
use crate::prefs::Prefs;

pub const DEFAULT_INNER: [f32; 2] = [1600.0, 940.0];
pub const MIN_INNER: [f32; 2] = [960.0, 600.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pos: Option<[f32; 2]>,
    size: [f32; 2],
    maximized: bool,
    fullscreen: bool,
}

pub fn viewport_from_prefs(prefs: &Prefs, title: impl Into<String>) -> egui::ViewportBuilder {
    let mut b = egui::ViewportBuilder::default().with_title(title.into()).with_inner_size(DEFAULT_INNER).with_min_inner_size(MIN_INNER);
    if prefs.main_window_fullscreen {
        return b.with_fullscreen(true);
    }
    if prefs.main_window_maximized {
        return b.with_maximized(true);
    }
    if let Some(size) = prefs.main_window_size {
        b = b.with_inner_size(size);
    }
    if let Some(pos) = prefs.main_window_pos
        && platform::window_positions()
        && let Some(at) = platform::usable_position(pos, None)
    {
        b = b.with_position(at);
    }
    b
}

pub fn snapshot_from_viewport(vp: &ViewportInfo, keep_pos: bool, prior_pos: Option<[f32; 2]>) -> Option<Snapshot> {
    if vp.minimized == Some(true) {
        return None;
    }
    let inner = vp.inner_rect?;
    if inner.width() <= 0.0 || inner.height() <= 0.0 {
        return None;
    }
    let size = [inner.width().round(), inner.height().round()];
    let pos = if keep_pos { vp.outer_rect.map(|r| [r.min.x.round(), r.min.y.round()]) } else { prior_pos };
    let maximized = vp.maximized.unwrap_or(false);
    let fullscreen = vp.fullscreen.unwrap_or(false);
    Some(Snapshot { pos, size, maximized, fullscreen })
}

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

pub fn remember(app: &mut App, ctx: &egui::Context) {
    if app.shot.is_some() {
        return;
    }
    let keep_pos = platform::window_positions();
    let prior = app.prefs.main_window_pos;
    let Some(snap) = ctx.input(|i| snapshot_from_viewport(i.viewport(), keep_pos, prior)) else { return };
    app.main_window_snap = Some(snap);
    persist_snapshot(app, snap);
}

pub fn remember_cached(app: &mut App) {
    if app.shot.is_some() {
        return;
    }
    let Some(snap) = app.main_window_snap else { return };
    persist_snapshot(app, snap);
}

fn persist_snapshot(app: &mut App, snap: Snapshot) {
    if !apply_snapshot(&mut app.prefs, snap) {
        return;
    }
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
    fn launch_restores_maximized_and_fullscreen() {
        let p = Prefs { main_window_fullscreen: true, ..Default::default() };
        assert_eq!(viewport_from_prefs(&p, "AniCraft").fullscreen, Some(true));
        let p = Prefs { main_window_maximized: true, ..Default::default() };
        assert_eq!(viewport_from_prefs(&p, "AniCraft").maximized, Some(true));
    }

    #[test]
    fn launch_uses_saved_place_when_on_screen() {
        let p = Prefs { main_window_size: Some([1200.0, 700.0]), main_window_pos: Some([80.0, 60.0]), ..Default::default() };
        let b = viewport_from_prefs(&p, "AniCraft");
        assert_eq!(b.inner_size, Some(Vec2::new(1200.0, 700.0)));
        assert_eq!(b.position, Some(Pos2::new(80.0, 60.0)));
    }

    #[test]
    fn launch_falls_back_when_place_is_off_screen() {
        let p = Prefs { main_window_size: Some([1200.0, 700.0]), main_window_pos: Some([90_000.0, 0.0]), ..Default::default() };
        let b = viewport_from_prefs(&p, "AniCraft");
        assert_eq!(b.inner_size, Some(Vec2::new(1200.0, 700.0)));
        assert!(b.position.is_none());
    }

    #[test]
    fn snapshot_skips_minimized() {
        let vp = ViewportInfo { minimized: Some(true), ..Default::default() };
        assert!(snapshot_from_viewport(&vp, true, None).is_none());
    }

    #[test]
    fn snapshot_keeps_prior_pos_on_wayland() {
        let snap = snapshot_from_viewport(&vp([1400.0, 900.0], [0.0, 0.0], Some(false), Some(false), None), false, Some([12.0, 8.0])).unwrap();
        assert_eq!(snap.pos, Some([12.0, 8.0]));
    }

    #[test]
    fn snapshot_reads_outer_place_when_positions_are_known() {
        let snap = snapshot_from_viewport(&vp([1400.0, 900.0], [50.0, 40.0], Some(false), Some(false), None), true, None).unwrap();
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