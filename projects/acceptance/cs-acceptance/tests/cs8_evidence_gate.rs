#![cfg(feature = "dx12")]

//! P0-5 端到端证据门：真实地图的正式呈现快照 → DX12 捕获 → Sparkle Harness
//! 独立证据验证器。报告本身不宣布通过；验证器必须拒绝篡改、旧提交、脏构建、
//! 失败状态、缺失产物和非法 JSON。

use std::path::{Path, PathBuf};

use cs_assets::{LoadOptions, discover_install, load_map};
use cs_game::identity::{
    BOOST_REV, CARGO_LOCK_SHA256, FEATURES, PRODUCT_COMMIT, RUSTC_VERSION, SOURCE_TREE_SHA256, TARGET,
    WORKTREE_DIRTY, current_binary_sha256, sha256_hex,
};
use cs_game::present::{render_with, scene_from_snapshot, write_capture};
use cs_game::session_descriptor;
use cs_runtime::CsRuntime;
use cs_scene::Scene;
use sparkle_harness::{
    Dx12Scene3dRenderer, EVIDENCE_SCHEMA, EvidenceArtifact, EvidenceBuild, EvidenceGeometry, EvidenceReport,
    EvidenceRequirements, EvidenceRun, verify_evidence_file, verify_evidence_json,
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const STEPS: u32 = 60;

fn content_root() -> Option<PathBuf> {
    let layout = match std::env::var("CS_CONTENT") {
        Ok(v) if !v.trim().is_empty() => discover_install(Some(Path::new(&v))),
        _ => discover_install(None),
    };
    match layout {
        Ok(layout) if layout.root.join("hl.exe").exists() => Some(layout.root),
        _ => None,
    }
}

#[test]
fn real_capture_report_is_accepted_and_tampering_is_rejected_independently() {
    let Some(root) = content_root() else {
        eprintln!("skip: 未找到本机 Half-Life/CS 安装，不伪造证据门通过");
        return;
    };
    let dir = std::env::var("CS_EVIDENCE_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| PathBuf::from(v).join("evidence-gate"))
        .unwrap_or_else(|| std::env::temp_dir().join(format!("cs8-evidence-gate-{}", std::process::id())));
    std::fs::create_dir_all(&dir).expect("create evidence gate dir");

    let layout = discover_install(Some(&root)).expect("install layout");
    let loaded = load_map(&layout, "cs_italy", LoadOptions { strict: true }).expect("strict cs_italy");
    let scene = Scene::from_map(loaded);
    scene.validate_strict().expect("strict scene");

    let descriptor = session_descriptor(&scene, WIDTH, HEIGHT);
    let mut runtime = CsRuntime::from_descriptor(descriptor.clone()).expect("runtime");
    runtime.run_fixed_steps(STEPS).expect("fixed steps");
    let snapshot = runtime.presentation_snapshot(&scene).expect("presentation snapshot");
    assert_eq!(snapshot.committed_step, u64::from(STEPS));
    assert_eq!(snapshot.light_step, 10, "60 logical steps -> 10 light steps");
    let scene3d = scene_from_snapshot(&scene, &snapshot).expect("scene from snapshot");
    let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
    let captured = render_with(&mut renderer, &scene3d).expect("render");

    let png_path = dir.join("cs_italy.png");
    write_capture(&png_path, &captured).expect("write capture");
    let png_bytes = std::fs::read(&png_path).expect("read capture artifact");
    assert!(!png_bytes.is_empty());
    let identified = captured.frame.object_ids.iter().filter(|id| **id != 0).count();
    assert!(identified > 0, "real capture must identify scene geometry pixels");
    assert!(captured.frame.triangles > 0);

    let visible: Vec<_> = scene.objects.iter().filter(|o| o.visible).collect();
    let vertices: u64 = visible.iter().map(|o| o.vertices.len() as u64).sum();
    let triangles: u64 = captured.frame.triangles as u64;
    let binary_sha256 = current_binary_sha256().expect("current binary hash");

    let report = EvidenceReport {
        schema: EVIDENCE_SCHEMA.to_string(),
        product: "counterstrike".to_string(),
        case: "capture.cs_italy.60".to_string(),
        mode: "product_capture_dx12".to_string(),
        status: "passed".to_string(),
        exit_code: 0,
        build: EvidenceBuild {
            product_commit: PRODUCT_COMMIT.to_string(),
            worktree_dirty: WORKTREE_DIRTY == "true",
            source_tree_sha256: SOURCE_TREE_SHA256.to_string(),
            cargo_lock_sha256: CARGO_LOCK_SHA256.to_string(),
            boost_rev: BOOST_REV.to_string(),
            features: FEATURES.to_string(),
            target: TARGET.to_string(),
            rustc_version: RUSTC_VERSION.to_string(),
            binary_sha256: binary_sha256.clone(),
        },
        run: EvidenceRun {
            run_id: format!("capture-italy-{}-{}", std::process::id(), snapshot.committed_step),
            runtime_identity: format!("{};{}", runtime.digest(), runtime.state().expect("state").digest()),
            session_identity: snapshot.content_identity.clone(),
            steps_committed: snapshot.committed_step,
            light_step: snapshot.light_step,
            presentation_digest: snapshot.digest(),
            // 真实断言：严格场景/快照、非空几何、非空像素识别、非空捕获三角形。
            assertions_total: 4,
            assertions_passed: 4,
        },
        geometry: EvidenceGeometry {
            objects: visible.len() as u64,
            vertices,
            triangles,
        },
        artifacts: vec![EvidenceArtifact {
            name: "cs_italy.png".to_string(),
            bytes: png_bytes.len() as u64,
            sha256: sha256_hex(&png_bytes),
        }],
    };
    let report_path = dir.join("cs_italy.evidence.json");
    let report_json = report.to_json();
    std::fs::write(&report_path, &report_json).expect("write report");

    let requirements = EvidenceRequirements {
        expected_product_commit: Some(PRODUCT_COMMIT.to_string()),
        expected_boost_rev: Some(BOOST_REV.to_string()),
        expected_binary_sha256: Some(binary_sha256.clone()),
        artifact_root: Some(dir.clone()),
    };
    let summary = verify_evidence_file(&report_path, &requirements)
        .expect("untampered real capture evidence must verify");
    assert_eq!(summary.artifacts, 1);

    // 1) 磁盘产物被篡改：即便保持同长度，SHA-256 也必须拒绝。
    let mut tampered_bytes = png_bytes.clone();
    tampered_bytes[12] ^= 0xff;
    std::fs::write(dir.join("tampered.png"), &tampered_bytes).expect("write tampered artifact");
    let mut tampered_report = report.clone();
    tampered_report.artifacts[0].name = "tampered.png".to_string();
    let error = verify_evidence_json(&tampered_report.to_json(), &requirements)
        .expect_err("tampered artifact must fail");
    assert!(error.0.contains("sha256 mismatch") || error.0.contains("length mismatch"), "{error}");

    // 2) 旧构建提交必须拒绝。
    let mut stale_requirements = requirements.clone();
    stale_requirements.expected_product_commit = Some("f".repeat(40));
    let error = verify_evidence_json(&report.to_json(), &stale_requirements).expect_err("stale commit");
    assert!(error.0.contains("stale product build"), "{error}");

    // 3) 脏工作树、失败状态、缺失产物和非法 JSON 全部拒绝。
    let mut dirty = report.clone();
    dirty.build.worktree_dirty = true;
    let error = verify_evidence_json(&dirty.to_json(), &requirements).expect_err("dirty build");
    assert!(error.0.contains("clean build"), "{error}");

    let mut failed = report.clone();
    failed.status = "failed".to_string();
    let error = verify_evidence_json(&failed.to_json(), &requirements).expect_err("failed status");
    assert!(error.0.contains("not `passed`"), "{error}");

    let mut missing = report.clone();
    missing.artifacts[0].name = "missing.png".to_string();
    let error = verify_evidence_json(&missing.to_json(), &requirements).expect_err("missing artifact");
    assert!(error.0.contains("missing"), "{error}");

    let invalid = report_json.replace("\"mode\":\"product_capture_dx12\"", r#""mode":"C:\Users\capture""#);
    let error = verify_evidence_json(&invalid, &requirements).expect_err("unescaped windows path");
    assert!(error.0.contains("invalid evidence JSON"), "{error}");

    let trailing = format!("{report_json} {{}}");
    let error = verify_evidence_json(&trailing, &requirements).expect_err("trailing json");
    assert!(error.0.contains("invalid evidence JSON"), "{error}");
}
