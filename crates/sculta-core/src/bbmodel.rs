//! Native Blockbench Generic project output from a Sculta scene.

use crate::export_opts::{effective_pivot, ExportSettings};
use crate::instancing::SceneExportNode;
use crate::math::Vec3;
use serde_json::{json, Map};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(not(target_arch = "wasm32"))]
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

const UV_SIZE: f64 = 16.0;

// Blockbench's file IDs are opaque UUID-shaped strings. Scope both hashes to
// the element kind so groups and meshes with the same name don't share IDs.
fn id(kind: &str, name: &str) -> String {
    fn hash(bytes: impl Iterator<Item = u8>, seed: u64) -> u64 {
        bytes.fold(seed, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
    }
    let key = kind.bytes().chain([0]).chain(name.bytes());
    let a = hash(key.clone(), 0xcbf29ce484222325);
    let b = hash(key, 0x84222325cbf29ce4);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        (a & 0x0fff) | 0x8000,
        (b >> 48 & 0x3fff) | 0x8000,
        b & 0xffffffffffff
    )
}

// Sculta is Z-up, Blockbench is Y-up. This is a rotation, not a reflection;
// the input numbers are kept at one authored unit per Blockbench unit.
fn bb_coordinates(p: Vec3) -> Result<[f64; 3], String> {
    let v = [p.x, p.z, -p.y];
    if v.iter().all(|x| x.is_finite()) {
        Ok(v.map(|x| if x == 0.0 { 0.0 } else { x }))
    } else {
        Err("cannot write non-finite Blockbench coordinates".into())
    }
}

pub(crate) fn project_bytes<'a>(
    nodes: impl IntoIterator<Item = SceneExportNode<'a>>,
    settings: &ExportSettings,
) -> Result<Vec<u8>, String> {
    let mut elements = Vec::new();
    let mut outliner = Vec::new();
    let mut grouped: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for node in nodes {
        let uuid = id("mesh", node.name);
        if !ids.insert(uuid.clone()) {
            return Err(format!(
                "duplicate Blockbench element ID for '{}'",
                node.name
            ));
        }
        let pivot = node.trs.apply_point(effective_pivot(node.mesh, settings));
        let mesh = node.world_mesh();
        if mesh.verts.is_empty() || mesh.faces.is_empty() {
            return Err(format!(
                "cannot write empty Blockbench mesh '{}'",
                node.name
            ));
        }
        let mut vertices = Map::new();
        for (i, vertex) in mesh.verts.iter().enumerate() {
            vertices.insert(format!("v{i}"), json!(bb_coordinates(*vertex - pivot)?));
        }
        let mut faces = Map::new();
        for (i, face) in mesh.faces.iter().enumerate() {
            if face.verts.len() < 3 || face.verts.iter().any(|&v| v >= mesh.verts.len()) {
                return Err(format!("invalid Blockbench face {i} in '{}'", node.name));
            }
            // Use the mesh kernel's triangulator rather than handing Blockbench
            // an n-gon (its editable mesh faces are triangles or quads).
            let triangles = mesh.triangulate_face_corners(i);
            if triangles.is_empty() {
                return Err(format!("cannot triangulate face {i} in '{}'", node.name));
            }
            for (j, corners) in triangles.into_iter().enumerate() {
                let mut keys = Vec::with_capacity(3);
                let mut uv = Map::new();
                for corner in corners {
                    let key = format!("v{}", face.verts[corner]);
                    let [u, v] = face.uvs.get(corner).copied().unwrap_or([0.0, 0.0]);
                    if !u.is_finite() || !v.is_finite() {
                        return Err(format!("non-finite UV on face {i} in '{}'", node.name));
                    }
                    uv.insert(
                        key.clone(),
                        json!([f64::from(u) * UV_SIZE, (1.0 - f64::from(v)) * UV_SIZE]),
                    );
                    keys.push(key);
                }
                faces.insert(
                    format!("f{i}_{j}"),
                    json!({"vertices": keys, "uv": uv, "texture": null}),
                );
            }
        }
        elements.push(json!({
            "name": node.name, "uuid": uuid, "type": "mesh",
            "origin": bb_coordinates(pivot)?, "rotation": [0, 0, 0],
            "color": 0, "export": true, "visibility": true,
            "vertices": vertices, "faces": faces
        }));
        if let Some(group) = node.group {
            grouped.entry(group).or_default().push(uuid);
        } else {
            outliner.push(json!(uuid));
        }
    }
    if elements.is_empty() {
        return Err("cannot write an empty Blockbench project".into());
    }
    let mut groups = Vec::new();
    for (name, children) in grouped {
        let uuid = id("group", name);
        if !ids.insert(uuid.clone()) {
            return Err(format!("duplicate Blockbench group ID for '{name}'"));
        }
        groups.push(json!({
            "name": name, "uuid": uuid, "origin": [0, 0, 0], "rotation": [0, 0, 0],
            "export": true, "visibility": true
        }));
        outliner.push(json!({"uuid": uuid, "isOpen": true, "children": children}));
    }
    serde_json::to_vec(&json!({
        "meta": {"format_version": "5.0", "model_format": "free", "box_uv": false},
        "name": "Sculta Project", "resolution": {"width": UV_SIZE, "height": UV_SIZE},
        "elements": elements, "groups": groups, "outliner": outliner, "textures": []
    }))
    .map_err(|e| format!("cannot serialize Blockbench project: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    // A re-run must not replace manual edits saved into an existing project.
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("create new Blockbench project {}: {e}", path.display()))?;
    file.write_all(bytes)
        .map_err(|e| format!("write Blockbench project {}: {e}", path.display()))
}
