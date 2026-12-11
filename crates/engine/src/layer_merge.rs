//! Merge several timeline layers into the bottom-most one (`layer.merge`).

use crate::{EngineError, Result, Session};
use anicraft_doc::{Element, ElementId, Keyframe, Layer, LayerId, LayerKind, evaluate_guided, guide_walk};
use serde_json::{Value, json};
use std::sync::Arc;

use crate::cmds_timeline::layer_targets;

fn mergeable(l: &Layer) -> Result<()> {
    match l.kind {
        LayerKind::Normal => {}
        LayerKind::Folder => return Err(EngineError::State("a folder holds layers; merge the layers inside it".into())),
        LayerKind::Mask => return Err(EngineError::State("a mask layer can't be merged; merge the masked layers under it".into())),
        LayerKind::Guide => return Err(EngineError::State("a guide layer can't be merged".into())),
        LayerKind::Camera => return Err(EngineError::State("the camera layer can't be merged".into())),
        LayerKind::Armature => return Err(EngineError::State("an armature layer can't be merged".into())),
    }
    if l.locked {
        return Err(EngineError::State(format!("'{}' is locked: unlock it before merging", l.name)));
    }
    if l.has_sounds() {
        return Err(EngineError::State(format!("'{}' holds sound: merge layers without sound first", l.name)));
    }
    Ok(())
}

/// Elements at `frame`, ignoring ids and instance names used only for authoring.
fn same_elements(a: &[Arc<Element>], b: &[Arc<Element>]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            let mut x = (**x).clone();
            let mut y = (**y).clone();
            x.id = ElementId(0);
            y.id = ElementId(0);
            x.name.clear();
            y.name.clear();
            x == y
        })
}

fn fresh_elements(s: &mut Session, src: &[Arc<Element>]) -> Vec<Arc<Element>> {
    src.iter()
        .map(|e| {
            let mut c = (**e).clone();
            c.id = ElementId(s.doc.alloc_id());
            Arc::new(c)
        })
        .collect()
}

fn elements_at(tl: &anicraft_doc::Timeline, layer: &Layer, frame: u32) -> Vec<Arc<Element>> {
    let guide = layer.parent.and_then(|p| tl.layer(p)).filter(|g| g.kind == LayerKind::Guide).and_then(|g| guide_walk(g, frame));
    evaluate_guided(layer, frame, guide.as_ref()).map(|(_, e)| e.into_owned()).unwrap_or_default()
}

fn merged_at(s: &Session, layers: &[LayerId], frame: u32) -> Vec<Arc<Element>> {
    let tl = s.timeline();
    let mut out = Vec::new();
    // Bottom to top, matching draw order.
    for id in layers.iter().rev() {
        let Some(layer) = tl.layer(*id) else { continue };
        out.extend(elements_at(tl, layer, frame));
    }
    out
}

/// Bake merged keyframes from `sources` (top to bottom among the selection).
fn merged_keyframes(s: &mut Session, target_end: u32, sources: &[LayerId]) -> Vec<Arc<Keyframe>> {
    let max_end = sources
        .iter()
        .filter_map(|id| s.timeline().layer(*id))
        .map(Layer::end_frame)
        .max()
        .unwrap_or(1)
        .max(target_end)
        .max(1);
    let mut out: Vec<Arc<Keyframe>> = Vec::new();
    let mut f = 0u32;
    while f < max_end {
        let merged = merged_at(s, sources, f);
        let mut duration = 1u32;
        while f + duration < max_end {
            let next = merged_at(s, sources, f + duration);
            if !same_elements(&merged, &next) {
                break;
            }
            duration += 1;
        }
        let mut k = Keyframe::new(f, duration);
        k.elements = fresh_elements(s, &merged);
        out.push(Arc::new(k));
        f += duration;
    }
    if out.is_empty() {
        out.push(Arc::new(Keyframe::new(0, max_end.max(1))));
    }
    out
}

pub(crate) fn merge_layers(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = layer_targets(s, p)?;
    if ids.len() < 2 {
        return Err(EngineError::State("select at least two layers to merge in the layer list".into()));
    }
    for id in &ids {
        let l = s.timeline().layer(*id).ok_or_else(|| EngineError::State(format!("no layer with id {}", id.0)))?;
        mergeable(l)?;
    }
    let target_id = *ids.last().ok_or_else(|| EngineError::State("no layer to merge into".into()))?;
    let target_end = s.timeline().layer(target_id).map_or(1, Layer::end_frame);
    let keys = merged_keyframes(s, target_end, &ids);
    crate::cmds_camera::keys_fit(LayerKind::Normal, keys.iter().map(|k| &**k))?;
    let removed: Vec<u64> = ids.iter().filter(|id| **id != target_id).map(|id| id.0).collect();
    let tl = crate::editing::edited_mut(&mut s.doc, s.scene, &s.editing)?;
    let target = tl.layer_mut(target_id).ok_or_else(|| EngineError::State("target layer vanished".into()))?;
    target.keyframes = keys;
    target.normalize();
    for id in removed.iter().map(|id| LayerId(*id)).collect::<Vec<_>>() {
        let Some(i) = tl.layers.iter().position(|l| l.id == id) else { continue };
        let up = tl.layers.get(i).and_then(|l| l.parent);
        for l in tl.layers.iter_mut().filter(|l| l.parent == Some(id)) {
            Arc::make_mut(l).parent = up;
        }
        tl.layers.remove(i);
        s.layer_sel.retain(|x| *x != id);
    }
    tl.repair_masks();
    s.layer = target_id;
    s.layer_sel = vec![target_id];
    s.selection.clear();
    Ok(json!({"layer": target_id.0, "merged": ids.len(), "removed": removed}))
}