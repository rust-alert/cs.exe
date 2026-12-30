//! CS7 产品 CLI 反例：失败必须返回非零退出码，诊断必须可读，不把失败报告当成功。

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn exe() -> &'static str {
    env!("CARGO_BIN_EXE_counterstrike")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "counterstrike-cli-{name}-{}-{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("t").replace("::", "_")
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

#[test]
fn p01_unknown_command_is_nonzero_and_explains_usage() {
    let out = Command::new(exe()).arg("not-a-command").output().expect("run product");
    assert_eq!(out.status.code(), Some(2), "unknown command must exit 2");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("未知命令"), "stderr must name the invalid command: {err}");
    assert!(!out.status.success());
}

#[test]
fn p02_nonzero_steps_cli_or_missing_install_fails() {
    let out = Command::new(exe())
        .args(["inspect", "--path", "Z:\\definitely-missing-half-life"])
        .output()
        .expect("run product");
    assert!(!out.status.success(), "missing install must be a failure");
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    // The OS path error is localized (Chinese or English runner), so require the
    // stable product prefix and requested path rather than one locale's wording.
    assert!(
        err.starts_with("counterstrike:")
            && err.contains("Z:\\definitely-missing-half-life")
            && (err.contains("os error 3") || err.contains("系统找不到") || err.contains("cannot find the path")),
        "missing install diagnostic must be readable: {err}"
    );
}

#[test]
fn p03_truncated_bsp_is_rejected_with_structure_error() {
    let root = scratch("truncated");
    let maps = root.join("cstrike").join("maps");
    let valve_gfx = root.join("valve").join("gfx");
    fs::create_dir_all(&maps).unwrap();
    fs::create_dir_all(&valve_gfx).unwrap();
    fs::write(root.join("hl.exe"), b"placeholder").unwrap();
    fs::write(valve_gfx.join("palette.lmp"), vec![0u8; 768]).unwrap();
    fs::write(maps.join("broken.bsp"), b"BSP30-broken").unwrap();

    let out = Command::new(exe())
        .args(["inspect", "--path"])
        .arg(&root)
        .args(["--map", "broken"])
        .output()
        .expect("run product");
    assert!(!out.status.success(), "truncated BSP must fail");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("BSP") || err.contains("lump") || err.contains("截断") || err.contains("版本"),
        "truncated BSP diagnostic must name structural failure: {err}"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn p04_capture_failure_without_install_is_nonzero() {
    let out = Command::new(exe())
        .args(["capture", "--path", "Z:\\definitely-missing-half-life", "--out", "unused.png"])
        .output()
        .expect("run product");
    assert!(!out.status.success(), "capture failure must exit non-zero");
    assert!(
        matches!(out.status.code(), Some(1) | Some(2)),
        "capture failure must use a documented nonzero code: {:?}",
        out.status.code()
    );
}

#[test]
fn p05_help_is_zero_and_non_empty() {
    let out = Command::new(exe()).arg("--help").output().expect("run product");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("counterstrike doctor"));
    assert!(text.contains("counterstrike report"));
}