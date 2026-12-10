use serde_json::Value;
use std::fs;
use std::process::{Command, Output};

fn run(dir: &std::path::Path, script: &str, extras: &[&str]) -> Output {
    let input = dir.join("scene.sculta");
    fs::write(&input, script).expect("write test input");
    Command::new(env!("CARGO_BIN_EXE_sculta"))
        .current_dir(dir)
        .args(["eval", "--strict"])
        .args(extras)
        .arg(input)
        .output()
        .expect("launch Sculta")
}

#[test]
fn native_generic_project_is_editable_data_and_protects_existing_files() {
    let dir = std::env::temp_dir().join(format!("sculta-bbmodel-test-{}", std::process::id()));
    fs::create_dir(&dir).expect("unique test output directory");
    let script = "units(\"mm\")\nbase = box(8, 12, 4, z0=0)\npin = box(2, 4, 6, z0=5)\n";
    let result = run(&dir, script, &["--scene", "--out", "assembly.bbmodel"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let path = dir.join("assembly.bbmodel");
    let bytes = fs::read(&path).expect("native Blockbench project");
    let model: Value = serde_json::from_slice(&bytes).expect("valid project JSON");
    assert_eq!(model["meta"]["model_format"], "free");
    let elements = model["elements"].as_array().expect("mesh records");
    assert_eq!(elements.len(), 2);
    assert_ne!(elements[0]["uuid"], elements[1]["uuid"]);
    assert_eq!(model["outliner"][0], elements[0]["uuid"]);
    assert_eq!(model["outliner"][1], elements[1]["uuid"]);
    assert!(model["textures"].as_array().expect("textures").is_empty());
    for element in elements {
        assert_eq!(element["type"], "mesh");
        assert_eq!(element["vertices"].as_object().expect("vertices").len(), 8);
        let faces = element["faces"].as_object().expect("faces");
        assert_eq!(faces.len(), 12);
        for face in faces.values() {
            let keys = face["vertices"].as_array().expect("face indices");
            assert_eq!(keys.len(), 3);
            assert!(keys.iter().all(|key| element["vertices"]
                .get(key.as_str().expect("vertex ID"))
                .is_some()));
        }
    }
    let base = elements.iter().find(|e| e["name"] == "base").expect("base");
    let vertices = base["vertices"].as_object().expect("vertices");
    for (axis, extent) in [8.0, 4.0, 12.0].into_iter().enumerate() {
        let (lo, hi) = vertices
            .values()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                let x = v[axis].as_f64().expect("coordinate");
                (lo.min(x), hi.max(x))
            });
        assert!((hi - lo - extent).abs() < 1e-8);
    }
    let result = run(&dir, script, &["--scene", "--out", "second.bbmodel"]);
    assert!(result.status.success());
    assert_eq!(
        bytes,
        fs::read(dir.join("second.bbmodel")).expect("second project")
    );
    let result = run(&dir, script, &["--scene", "--out", "assembly.bbmodel"]);
    assert!(
        !result.status.success(),
        "existing project would be overwritten"
    );
    assert_eq!(bytes, fs::read(&path).expect("preserved original project"));

    let result = run(&dir, script, &["--out", "one.bbmodel"]);
    assert!(result.status.success());
    let one: Value =
        serde_json::from_slice(&fs::read(dir.join("one.bbmodel")).expect("single model"))
            .expect("project JSON");
    assert_eq!(one["elements"].as_array().expect("selected mesh").len(), 1);
    assert_eq!(one["elements"][0]["name"], "pin");
    let result = run(&dir, script, &["--scene", "--out", "assembly.glb"]);
    assert!(result.status.success());
    assert_eq!(
        &fs::read(dir.join("assembly.glb")).expect("GLB")[..4],
        b"glTF"
    );
}

#[test]
fn blockbench_project_preserves_group_and_nonzero_pivot() {
    let dir = std::env::temp_dir().join(format!("sculta-bbmodel-pivot-{}", std::process::id()));
    fs::create_dir(&dir).expect("unique test output directory");
    let script = "crate = box(2, 4, 1) | move(0, 0, 3) | group(\"rig\")\n";
    let result = run(
        &dir,
        script,
        &["--scene", "--pivot", "base", "--out", "rig.bbmodel"],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let p: Value =
        serde_json::from_slice(&fs::read(dir.join("rig.bbmodel")).expect("project")).expect("JSON");
    assert_eq!(p["groups"][0]["name"], "rig");
    assert_eq!(p["groups"][0]["uuid"], p["outliner"][0]["uuid"]);
    assert_eq!(p["elements"][0]["uuid"], p["outliner"][0]["children"][0]);
    assert_eq!(
        p["elements"][0]["origin"],
        serde_json::json!([0.0, 2.5, 0.0])
    );
    assert_eq!(
        p["elements"][0]["vertices"]
            .as_object()
            .expect("vertices")
            .values()
            .map(|v| v[1].as_f64().expect("local y"))
            .fold(f64::INFINITY, f64::min),
        0.0
    );
}
