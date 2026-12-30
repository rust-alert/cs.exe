//! P01–P10 反例与正例：每条失败规则必须返回稳定字段、精确步号，并写证据目录。

use cs_acceptance::evidence::*;
use std::{fs, path::PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "counterstrike-p-{name}-{}-{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("t").replace("::", "_")
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn emit(code: &str, case: &str, error: &EvidenceError) {
    if let Some(root) = std::env::var_os("CS_EVIDENCE_DIR").map(PathBuf::from) {
        let dir = root.join("p-contracts").join(code);
        fs::create_dir_all(&dir).unwrap();
        let step = error.step.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string());
        let msg = error.message.replace('\\', "\\\\").replace('"', "\\\"");
        fs::write(
            dir.join("report.json"),
            format!(
                "{{\"case\":\"{code}\",\"fixture\":\"{case}\",\"passed\":true,\"expected_failure\":true,\"error_code\":\"{}\",\"field\":\"{}\",\"step\":{},\"message\":\"{msg}\"}}",
                error.code, error.field, step
            ),
        )
        .unwrap();
    }
}

#[test]
fn p01_failed_report_with_zero_exit_or_mismatched_code_is_rejected() {
    let e = check_exit_consistency(false, Some(1), 0).unwrap_err();
    assert_eq!((e.code, e.field), ("P01", "exit_code"));
    emit("P01", "failed_report_exited_zero", &e);
    let e = check_exit_consistency(true, Some(0), 1).unwrap_err();
    assert_eq!((e.code, e.field), ("P01", "exit_code"));
    assert!(check_exit_consistency(true, Some(0), 0).is_ok());
    let e = check_exit_consistency(true, None, 0).unwrap_err();
    assert_eq!(e.field, "exit_code");
}

#[test]
fn p02_passed_with_zero_assertions_is_rejected() {
    let e = check_assertions(0, true).unwrap_err();
    assert_eq!((e.code, e.field), ("P02", "assertions"));
    emit("P02", "zero_assertions", &e);
    assert!(check_assertions(1, true).is_ok());
}

#[test]
fn p03_scenario_not_executed_is_rejected() {
    let e = check_scenario_executed(0, 0).unwrap_err();
    assert_eq!((e.code, e.field, e.step), ("P03", "scenario", Some(0)));
    emit("P03", "zero_frames", &e);
    let e = check_scenario_executed(3, 0).unwrap_err();
    assert_eq!(e.step, Some(0));
    assert!(check_scenario_executed(1, 1).is_ok());
}

#[test]
fn p04_headless_window_observation_is_rejected() {
    let e = check_headless_window(true).unwrap_err();
    assert_eq!((e.code, e.field), ("P04", "window"));
    emit("P04", "visible_window_in_headless", &e);
    assert!(check_headless_window(false).is_ok());
}

#[test]
fn p05_worker_timeout_without_reclaim_is_rejected_and_reclaim_passes() {
    let e = check_worker_timeout(3001, 3000, false).unwrap_err();
    assert_eq!((e.code, e.field), ("P05", "worker.timeout_ms"));
    emit("P05", "stale_worker_not_reclaimed", &e);
    assert!(check_worker_timeout(3001, 3000, true).is_ok());
    assert!(check_worker_timeout(1000, 3000, false).is_ok());
}

#[test]
fn p06_missing_or_empty_evidence_file_is_rejected_with_filename() {
    let root = scratch("p06");
    fs::write(root.join("run.json"), b"{\"ok\":true}").unwrap();
    fs::write(root.join("diff-report.json"), b"").unwrap();
    let e = check_required_files(&root, &["run.json", "diff-report.json"]).unwrap_err();
    assert_eq!((e.code, e.field), ("P06", "evidence_file"));
    assert!(e.message.contains("diff-report.json") && e.message.contains("empty"));
    emit("P06", "empty_diff_report", &e);
    let e = check_required_files(&root, &["run.json", "object-id.u32"]).unwrap_err();
    assert!(e.message.contains("object-id.u32") && e.message.contains("missing"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn p07_all_clear_frame_is_rejected() {
    let e = check_not_all_clear(0, 640 * 360).unwrap_err();
    assert_eq!((e.code, e.field), ("P07", "pixels"));
    emit("P07", "all_clear_frame", &e);
    let e = check_not_all_clear(0, 0).unwrap_err();
    assert_eq!(e.code, "P07");
    assert!(check_not_all_clear(1, 100).is_ok());
}

#[test]
fn p08_missing_material_is_rejected_even_with_nonblack_pixels() {
    let e = check_material_coverage(&[29, 31], 120_000).unwrap_err();
    assert_eq!((e.code, e.field), ("P08", "material"));
    assert!(e.message.contains("120000"));
    emit("P08", "missing_material_waived_by_pixels", &e);
    assert!(check_material_coverage(&[], 120_000).is_ok());
}

#[test]
fn p09_camera_frame_step_mismatch_reports_exact_step_and_field() {
    let e = check_camera_frame_step(37, 38).unwrap_err();
    assert_eq!((e.code, e.field, e.step), ("P09", "camera_step", Some(37)));
    assert!(e.to_string().contains("step 37"));
    emit("P09", "camera_step_37_frame_step_38", &e);
    assert!(check_camera_frame_step(37, 37).is_ok());
}

#[test]
fn p10_missing_diff_report_or_unsubstantiated_pass_is_rejected() {
    let e = check_final_report(true, false, 4, 60).unwrap_err();
    assert_eq!((e.code, e.field, e.step), ("P10", "diff_report", Some(60)));
    emit("P10", "missing_diff_report", &e);
    let e = check_final_report(true, true, 0, 60).unwrap_err();
    assert_eq!((e.code, e.field), ("P10", "final_report"));
    let e = check_final_report(true, true, 4, 0).unwrap_err();
    assert_eq!(e.step, Some(0));
    assert!(check_final_report(true, true, 4, 60).is_ok());
}