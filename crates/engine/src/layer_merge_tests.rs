//! Tests for `layer.merge`.

use crate::Session;
use anicraft_doc::{ElementKind, LayerId, Paint};
use serde_json::json;

fn run(s: &mut Session, id: &str, p: serde_json::Value) -> serde_json::Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn blank() -> Session {
    let mut s = Session::new(anicraft_doc::Document::default());
    run(&mut s, "draw.object_drawing", json!({"on": false}));
    s
}

fn layer_ids(s: &Session) -> Vec<LayerId> {
    s.timeline().layers.iter().filter(|l| l.kind == anicraft_doc::LayerKind::Normal).map(|l| l.id).collect()
}

fn pick(s: &mut Session, ids: &[LayerId]) {
    assert!(!ids.is_empty());
    run(s, "layer.select", json!({"layer": ids[0].0, "add": "toggle"}));
    for id in &ids[1..] {
        run(s, "layer.select", json!({"layer": id.0, "add": "toggle"}));
    }
}

fn rect_on(s: &mut Session, layer: LayerId, frame: u32, x: f64, color: u32) {
    s.layer = layer;
    s.set_frame(frame);
    run(s, "timeline.insert_keyframe", json!({"frame": frame}));
    run(
        s,
        "draw.rect",
        json!({"x": x, "y": 0, "w": 10, "h": 10, "fill": format!("#{:06x}", color), "stroke": null}),
    );
}

fn count_shapes(s: &mut Session, layer: LayerId, frame: u32) -> usize {
    s.set_frame(frame);
    s.layer = layer;
    s.visible_elements()
        .iter()
        .filter(|e| matches!(e.kind, ElementKind::Shape(_)))
        .count()
}

#[test]
fn merge_layers_into_the_bottom_one_preserves_draw_order() {
    let mut s = blank();
    let mut ids = layer_ids(&s);
    while ids.len() < 3 {
        run(&mut s, "layer.new", json!({}));
        ids = layer_ids(&s);
    }
    let [top, mid, bottom] = [ids[0], ids[1], ids[2]];
    rect_on(&mut s, bottom, 0, 0.0, 0xff0000);
    rect_on(&mut s, mid, 0, 20.0, 0x00ff00);
    rect_on(&mut s, top, 0, 40.0, 0x0000ff);
    pick(&mut s, &[top, mid, bottom]);
    let v = run(&mut s, "layer.merge", json!({}));
    assert_eq!(v["layer"].as_u64(), Some(bottom.0));
    assert_eq!(layer_ids(&s).len(), 1);
    assert_eq!(count_shapes(&mut s, bottom, 0), 3);
    let fills: Vec<String> = s
        .visible_elements()
        .iter()
        .filter_map(|e| match &e.kind {
            ElementKind::Shape(sh) => sh.fill.as_ref().and_then(|p| match p {
                Paint::Solid(c) => Some(c.to_hex()),
                _ => None,
            }),
            _ => None,
        })
        .collect();
    assert_eq!(fills, vec!["#ff0000".to_string(), "#00ff00".to_string(), "#0000ff".to_string()], "bottom to top");
}

#[test]
fn merge_non_adjacent_layers_and_mismatched_keys() {
    let mut s = blank();
    while layer_ids(&s).len() < 4 {
        run(&mut s, "layer.new", json!({}));
    }
    let ids = layer_ids(&s);
    let top = ids[0];
    let gap = ids[1];
    let bottom = ids[3];
    rect_on(&mut s, bottom, 0, 0.0, 0xff0000);
    rect_on(&mut s, bottom, 5, 0.0, 0xff0000);
    rect_on(&mut s, top, 5, 10.0, 0x0000ff);
    run(&mut s, "layer.merge", json!({"layers": [top.0, bottom.0]}));
    assert_eq!(layer_ids(&s).len(), 3, "layers between the merge stay");
    assert_eq!(count_shapes(&mut s, bottom, 0), 1);
    assert_eq!(count_shapes(&mut s, bottom, 5), 2);
    assert_eq!(s.timeline().layer(gap).map(|l| l.id), Some(gap));
}

#[test]
fn merge_undo_restores_every_layer() {
    let mut s = blank();
    while layer_ids(&s).len() < 2 {
        run(&mut s, "layer.new", json!({}));
    }
    let [top, bottom] = [layer_ids(&s)[0], layer_ids(&s)[1]];
    rect_on(&mut s, bottom, 0, 0.0, 0xff0000);
    rect_on(&mut s, top, 0, 20.0, 0x00ff00);
    pick(&mut s, &[top, bottom]);
    run(&mut s, "layer.merge", json!({}));
    assert_eq!(layer_ids(&s).len(), 1);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(layer_ids(&s).len(), 2);
    assert_eq!(count_shapes(&mut s, bottom, 0), 1);
    assert_eq!(count_shapes(&mut s, top, 0), 1);
}

#[test]
fn merge_refuses_one_layer_mask_guide_and_locked() {
    let mut s = blank();
    let art = layer_ids(&s)[0];
    assert!(s.execute("layer.merge", &json!({})).is_err());
    run(&mut s, "layer.new", json!({}));
    let second = layer_ids(&s)[1];
    pick(&mut s, &[art, second]);
    run(&mut s, "layer.toggle_lock", json!({"layer": second.0, "on": true}));
    assert!(s.execute("layer.merge", &json!({})).is_err());
    run(&mut s, "layer.toggle_lock", json!({"layer": second.0, "on": false}));
    run(&mut s, "layer.toggle_mask", json!({"layer": art.0}));
    pick(&mut s, &[art, second]);
    assert!(s.execute("layer.merge", &json!({})).is_err());
}

#[test]
fn merge_bakes_a_classic_tween_on_the_upper_layer() {
    let mut s = blank();
    while layer_ids(&s).len() < 2 {
        run(&mut s, "layer.new", json!({}));
    }
    let [top, bottom] = [layer_ids(&s)[0], layer_ids(&s)[1]];
    rect_on(&mut s, top, 0, 0.0, 0x0000ff);
    s.layer = top;
    s.set_frame(10);
    run(&mut s, "timeline.insert_keyframe", json!({}));
    run(&mut s, "draw.rect", json!({"x": 50, "y": 0, "w": 10, "h": 10, "fill": "#0000ff", "stroke": null}));
    run(&mut s, "timeline.create_tween", json!({}));
    rect_on(&mut s, bottom, 0, 0.0, 0xff0000);
    run(&mut s, "layer.merge", json!({"layers": [top.0, bottom.0]}));
    assert_eq!(layer_ids(&s).len(), 1);
    assert_eq!(count_shapes(&mut s, bottom, 0), 2);
    assert_eq!(count_shapes(&mut s, bottom, 10), 2);
    assert!(s.timeline().layer(bottom).is_some_and(|l| l.keyframes.len() > 1), "the tween becomes several baked spans on the merged layer");
}