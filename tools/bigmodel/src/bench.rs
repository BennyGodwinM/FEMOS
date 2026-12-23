//! Times each step between a deck on disk and an interactive viewport.

use crate::mem;
use glam::Vec2;
use serde_json::{json, Value};
use sf_scene::{
    build_annotations, build_scene, AnnotationOptions, Camera, PickIndex, PickMode, PickWhat, Picker, Rect, SceneOptions,
};
use std::hint::black_box;
use std::path::Path;
use std::time::Instant;

const VIEWPORT: Vec2 = Vec2::new(1600.0, 900.0);
const TOLERANCE: f32 = 6.0;
const MB: f64 = 1024.0 * 1024.0;

struct Stage {
    name: String,
    seconds: f64,
    /// Working set when the stage ended and the process peak up to then, MB.
    memory: Option<(f64, f64)>,
}

#[derive(Default)]
struct Stages(Vec<Stage>);

impl Stages {
    fn record(&mut self, name: &str, seconds: f64) {
        let memory = mem::working_set().map(|(now, peak)| (now as f64 / MB, peak as f64 / MB));
        let m = memory.map_or(String::new(), |(now, peak)| format!("{now:>10.0} MB {peak:>10.0} MB"));
        println!("{name:<26} {seconds:>10.4} s {m}");
        self.0.push(Stage { name: name.to_string(), seconds, memory });
    }

    fn time<T>(&mut self, name: &str, f: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let out = f();
        self.record(name, start.elapsed().as_secs_f64());
        out
    }
}

/// Small deterministic generator (xorshift) for the pick positions.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn percentiles(mut seconds: Vec<f64>) -> Value {
    seconds.sort_by(f64::total_cmp);
    let at = |q: f64| seconds.get(((seconds.len() as f64 - 1.0) * q).round() as usize).copied().unwrap_or(0.0) * 1e3;
    let mean = seconds.iter().sum::<f64>() / seconds.len().max(1) as f64 * 1e3;
    json!({ "count": seconds.len(), "mean_ms": mean, "median_ms": at(0.5), "p95_ms": at(0.95), "max_ms": at(1.0) })
}

pub fn run(path: &Path, json_path: Option<&Path>, picks: usize) -> Result<(), String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    let inp = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("inp"));
    println!("{} ({:.1} MB)", path.display(), size as f64 / MB);
    println!("{:<26} {:>12} {:>13} {:>13}", "stage", "time", "working set", "peak");
    let mut stages = Stages::default();

    let (model, warnings) = stages.time("read deck", || {
        if inp {
            sf_calculix::read_inp_file(path).map(|i| (i.model, i.warnings)).map_err(|e| e.to_string())
        } else {
            sf_nastran::read_bdf_file(path).map(|i| (i.model, i.warnings)).map_err(|e| e.to_string())
        }
    })?;
    println!(
        "  {} nodes, {} elements, {} passthrough entries, {} warnings",
        model.nodes.len(),
        model.elements.len(),
        model.passthrough.len(),
        warnings.len()
    );
    for w in warnings.iter().take(20) {
        println!("  warning: {w}");
    }

    drop(black_box(stages.time("node_positions", || model.node_positions())));
    let issues = stages.time("validate", || sf_model::validate::validate(&model));
    println!("  {} validation issues", issues.len());
    for i in issues.iter().take(3) {
        println!("  issue: {}", i.message);
    }
    let issue_count = issues.len();
    drop(issues);

    let scene = stages.time("build_scene", || build_scene(&model, &SceneOptions::default(), None));
    println!(
        "  {} triangles, {} segments, {} points, {} nodes",
        scene.tri_element.len(),
        scene.line_element.len(),
        scene.points.len(),
        scene.nodes.len()
    );
    drop(black_box(stages.time("build_annotations", || build_annotations(&model, &AnnotationOptions::default()))));

    let mut camera = Camera::default();
    camera.fit(scene.bounds.ok_or("the scene is empty")?, VIEWPORT.x / VIEWPORT.y);
    let picker = Picker::new(&scene, &camera, VIEWPORT);
    // Built once per scene and kept by the caller.
    let index = PickIndex::new();
    stages.time("build pick index", || index.prepare(&scene));
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    // Screen points over the middle of the view, where the model is.
    let mut point = || Vec2::new(0.2 + 0.6 * rng.unit(), 0.2 + 0.6 * rng.unit()) * VIEWPORT;
    let (mut node_times, mut element_times) = (Vec::new(), Vec::new());
    let (mut node_hits, mut element_hits) = (0, 0);
    let start = Instant::now();
    for i in 0..picks {
        let at = point();
        let t = Instant::now();
        if i % 2 == 0 {
            node_hits += usize::from(black_box(index.pick_node(&picker, at, TOLERANCE)).is_some());
            node_times.push(t.elapsed().as_secs_f64());
        } else {
            element_hits += usize::from(black_box(index.pick_element(&picker, at, TOLERANCE)).is_some());
            element_times.push(t.elapsed().as_secs_f64());
        }
    }
    stages.record(&format!("{picks} picks"), start.elapsed().as_secs_f64());
    let (node_pick, element_pick) = (percentiles(node_times), percentiles(element_times));
    println!("  node pick {node_pick} ({node_hits} hits)");
    println!("  element pick {element_pick} ({element_hits} hits)");

    // The same picks without the index, as a caller that keeps none would get.
    let (mut node_scan, mut element_scan) = (Vec::new(), Vec::new());
    for i in 0..picks.min(100) {
        let at = point();
        let t = Instant::now();
        if i % 2 == 0 {
            black_box(picker.pick_node(at, TOLERANCE));
            node_scan.push(t.elapsed().as_secs_f64());
        } else {
            black_box(picker.pick_element(at, TOLERANCE));
            element_scan.push(t.elapsed().as_secs_f64());
        }
    }
    let (node_scan, element_scan) = (percentiles(node_scan), percentiles(element_scan));
    println!("  unindexed node pick {node_scan}");
    println!("  unindexed element pick {element_scan}");

    let rect = Rect::from_corners(VIEWPORT * 0.375, VIEWPORT * 0.625);
    let boxed = stages.time("box pick (visible only)", || {
        picker.pick_box(rect, PickMode::Touching, PickWhat::Elements, true)
    });
    println!("  {} elements in the box", boxed.len());
    let (triangles, segments) = (scene.tri_element.len(), scene.line_element.len());
    drop(boxed);
    drop(scene);

    let native = path.with_extension("sfm");
    stages.time("save .sfm", || sf_model::io::save(&model, &native)).map_err(|e| e.to_string())?;
    let native_size = std::fs::metadata(&native).map_err(|e| e.to_string())?.len();
    let loaded = stages.time("load .sfm", || sf_model::io::load(&native)).map_err(|e| e.to_string())?;
    let same = loaded == model;
    println!("  {:.1} MB on disk, reloaded model equal: {same}", native_size as f64 / MB);

    let report = json!({
        "deck": path.display().to_string(),
        "deck_mb": size as f64 / MB,
        "nodes": model.nodes.len(),
        "elements": model.elements.len(),
        "warnings": warnings,
        "validation_issues": issue_count,
        "triangles": triangles,
        "segments": segments,
        "native_mb": native_size as f64 / MB,
        "native_round_trip_equal": same,
        "physical_memory_mb": mem::physical().map(|(total, _)| total as f64 / MB),
        "available_memory_mb": mem::physical().map(|(_, free)| free as f64 / MB),
        "node_pick": node_pick,
        "element_pick": element_pick,
        "unindexed_node_pick": node_scan,
        "unindexed_element_pick": element_scan,
        "stages": stages.0.iter().map(|s| json!({
            "stage": s.name,
            "seconds": s.seconds,
            "working_set_mb": s.memory.map(|m| m.0),
            "peak_working_set_mb": s.memory.map(|m| m.1),
        })).collect::<Vec<_>>(),
    });
    let json_path = json_path.map_or_else(|| path.with_extension(if inp { "inp.json" } else { "bdf.json" }), Path::to_path_buf);
    let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    std::fs::write(&json_path, text).map_err(|e| format!("{}: {e}", json_path.display()))?;
    println!("written {}", json_path.display());
    Ok(())
}
