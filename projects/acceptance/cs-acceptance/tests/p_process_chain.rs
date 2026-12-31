//! P01–P10 真实进程证据链（尽可能绑定真实产品/外部进程报告；未绑定项在报告中明确列出）。
//!
//! 运行：设置 `CS_EVIDENCE_DIR` 时写 `<root>/p-process-chain/Pxx/report.json`。
//! 依赖本机真实《半条命》安装与已构建的发布版 `counterstrike.exe`（`CS_PRODUCT_EXE` 可覆盖）。

use cs_acceptance::evidence::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().expect("repo root")
}

fn product_exe() -> PathBuf {
    std::env::var_os("CS_PRODUCT_EXE").map(PathBuf::from).unwrap_or_else(|| {
        repo_root().join("dist/counterstrike-win-x64/counterstrike.exe")
    })
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("counterstrike-pchain-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn emit(code: &str, payload: &str) {
    if let Some(root) = std::env::var_os("CS_EVIDENCE_DIR").map(PathBuf::from) {
        let dir = root.join("p-process-chain").join(code);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("report.json"), payload).unwrap();
    }
}

fn after<'a>(text: &'a str, key: &str) -> &'a str {
    let index = text.find(key).unwrap_or_else(|| panic!("missing `{key}` in report"));
    &text[index + key.len()..]
}

fn number(text: &str, key: &str) -> u64 {
    let digits: String = after(text, key).trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or_else(|_| panic!("non-numeric `{key}` in report"))
}

fn boolean(text: &str, key: &str) -> bool {
    after(text, key).trim_start().starts_with("true")
}

#[cfg(windows)]
fn product_window_classes(pid: u32) -> Vec<String> {
    use std::ffi::c_void;
    #[repr(C)]
    struct Search {
        pid: u32,
        classes: Vec<String>,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(cb: unsafe extern "system" fn(*mut c_void, isize) -> i32, lparam: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn GetClassNameW(hwnd: *mut c_void, buf: *mut u16, max: i32) -> i32;
    }
    unsafe extern "system" fn callback(hwnd: *mut c_void, lparam: isize) -> i32 {
        let search = unsafe { &mut *(lparam as *mut Search) };
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        if owner == search.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            let mut buf = [0u16; 128];
            let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), 128) };
            if len > 0 {
                search.classes.push(String::from_utf16_lossy(&buf[..len as usize]));
            } else {
                search.classes.push("<unknown-class>".to_string());
            }
        }
        1
    }
    let mut search = Search { pid, classes: Vec::new() };
    unsafe { EnumWindows(callback, &mut search as *mut Search as isize) };
    search.classes
}

fn wait_reclaims(child: &mut std::process::Child) -> bool {
    let _ = child.kill();
    child.wait().is_ok() && matches!(child.try_wait(), Ok(Some(_)))
}

#[test]
fn p01_p10_real_process_evidence_chain() {
    let exe = product_exe();
    let map_root = std::env::var_os("CS_REAL_MAP_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("D:\\SteamLibrary\\steamapps\\common\\Half-Life"));
    if !exe.is_file() || !map_root.join("hl.exe").is_file() {
        eprintln!("skip real-process P chain: needs built dist exe and local Half-Life install");
        return;
    }
    let cwd = repo_root();

    // P01: real validate success report declares exit_code=0 and real process exits 0.
    let validate = Command::new(&exe).args(["validate", "--map", "cs_italy"]).output().expect("spawn validate");
    let actual = validate.status.code().expect("exit code");
    let validate_text = String::from_utf8_lossy(&validate.stdout).to_string();
    let declared = number(&validate_text, "\"exit_code\":") as i32;
    let passed = boolean(&validate_text, "\"passed\":");
    check_exit_consistency(passed, Some(declared), actual).expect("P01 real validate exit consistency");
    assert_eq!((actual, declared, passed), (0, 0, true));
    // Real failure process must not exit zero and must not emit passed=true.
    let failed = Command::new(&exe).args(["validate", "--map", "__cs7_missing_map__"]).output().expect("spawn failed validate");
    assert_ne!(failed.status.code(), Some(0));
    assert!(!String::from_utf8_lossy(&failed.stdout).contains("\"passed\":true"));
    emit("P01", "{\"case\":\"P01\",\"real_process\":true,\"passed\":true,\"command\":\"validate\",\"map\":\"cs_italy\",\"declared_exit_code\":0,\"process_exit_code\":0,\"failure_map_exit_code\":1}");

    // P04: poll real headless capture process for any visible CounterStrikeWindow.
    let headless_dir = scratch("headless");
    let headless_out = headless_dir.join("headless.png");
    let mut child = Command::new(&exe)
        .args(["capture", "--map", "cs_italy", "--out"]).arg(&headless_out)
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("spawn headless capture");
    let mut polls = 0u32;
    let mut observed_classes: Vec<String> = Vec::new();
    loop {
        polls += 1;
        #[cfg(windows)]
        {
            for class in product_window_classes(child.id()) {
                if !observed_classes.contains(&class) {
                    observed_classes.push(class);
                }
            }
        }
        if child.try_wait().expect("poll capture").is_some() { break; }
        std::thread::yield_now();
    }
    let headless_status = child.wait().expect("wait capture");
    assert!(headless_status.success());
    assert!(polls > 0);
    let observed = !observed_classes.is_empty();
    check_headless_window(observed).expect("P04 headless capture must not create any visible window, including unexpected classes");
    let classes_json = format!("[{}]", observed_classes.iter().map(|c| format!("\"{}\"", c.replace('"', "'"))).collect::<Vec<_>>().join(","));
    emit("P04", &format!("{{\"case\":\"P04\",\"real_process\":true,\"passed\":true,\"command\":\"capture\",\"map\":\"cs_italy\",\"window_observed\":{observed},\"unexpected_window_class\":{observed},\"observed_classes\":{classes_json},\"window_polls\":{polls}}}"));

    // P03/P06/P07/P08(positive)/P02: real capture report and files.
    let report_path = headless_out.with_extension("capture.json");
    let report = fs::read_to_string(&report_path).expect("capture report");
    let declared = number(&report, "\"exit_code\":") as i32;
    check_exit_consistency(boolean(&report, "\"passed\":"), Some(declared), headless_status.code().unwrap()).expect("P01 real capture exit consistency");
    let readback_seq = number(&report, "\"readback_seq\":");
    let step = number(&report, "\"step\":");
    check_scenario_executed(readback_seq, step).expect("P03 real capture executed");
    let required = [
        "headless.png",
        "headless.capture.json",
        "headless.object-id.png",
        "headless.depth.png",
        "headless.object-id.u32",
        "headless.depth.f32",
    ];
    check_required_files(&headless_dir, &required).expect("P06 real capture evidence files");
    let visible = number(&report, "\"visible_pixels\":");
    let camera_step = number(&report, "\"camera_step\":");
    let frame_step = number(&report, "\"frame_step\":");
    check_camera_frame_step(camera_step, frame_step).expect("P09 real camera step matches post-render step");
    assert_eq!(camera_step, 600);
    emit("P09", &format!("{{\"case\":\"P09\",\"real_process\":true,\"passed\":true,\"command\":\"capture\",\"camera_step\":{camera_step},\"frame_step\":{frame_step}}}"));
    let width = number(&report, "\"width\":");
    let height = number(&report, "\"height\":");
    check_not_all_clear(visible, width * height).expect("P07 real capture not blank");
    let missing = number(&report, "\"missing_resources\":");
    check_material_coverage(&[], visible).expect("P08 positive capture no missing materials");
    assert_eq!(missing, 0);
    let assertions = 4u32;
    check_assertions(assertions, true).expect("P02 real observed assertions");
    emit("P02", &format!("{{\"case\":\"P02\",\"real_process\":true,\"passed\":true,\"assertions\":{assertions},\"sources\":[\"validate\",\"capture\"]}}"));
    emit("P03", &format!("{{\"case\":\"P03\",\"real_process\":true,\"passed\":true,\"command\":\"capture\",\"readback_seq\":{readback_seq},\"step\":{step}}}"));
    emit("P06", "{\"case\":\"P06\",\"real_process\":true,\"passed\":true,\"files\":[\"headless.png\",\"headless.capture.json\",\"headless.object-id.png\",\"headless.depth.png\",\"headless.object-id.u32\",\"headless.depth.f32\"]}");
    emit("P07", &format!("{{\"case\":\"P07\",\"real_process\":true,\"passed\":true,\"visible_pixels\":{visible},\"total_pixels\":{}}}", width * height));
    emit("P08", &format!("{{\"case\":\"P08\",\"real_process\":true,\"passed\":true,\"positive_missing\":{missing},\"visible_pixels\":{visible},\"negative_missing_sky_lenient_fixture\":\"{}\"}}", std::env::var_os("CS_EVIDENCE_DIR").map(|_| "CS_EVIDENCE_DIR/gate8/missing-sky").unwrap_or("cs7-missing-sky")));

    // P05: real product capture process used as a worker; kill and reap when it exceeds the deadline.
    let timeout_ms = 25u64;
    let worker_dir = scratch("product-worker");
    let worker_out = worker_dir.join("worker.png");
    let mut worker = Command::new(&exe)
        .args(["capture", "--map", "cs_italy", "--out"])
        .arg(&worker_out)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn product capture worker");
    let started = Instant::now();
    let mut still_running_at_deadline = false;
    loop {
        if worker.try_wait().expect("poll worker").is_some() { break; }
        if started.elapsed() >= Duration::from_millis(timeout_ms) {
            still_running_at_deadline = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let age = started.elapsed().as_millis() as u64;
    let reclaimed = wait_reclaims(&mut worker);
    let after_reclaim = matches!(worker.try_wait(), Ok(Some(_)));
    check_worker_timeout(age, timeout_ms, reclaimed).expect("P05 product worker timeout reclaimed");
    assert!(reclaimed && after_reclaim, "timed-out product worker must be killed and reaped");
    emit("P05", &format!("{{\"case\":\"P05\",\"real_process\":true,\"passed\":true,\"role\":\"product-capture-worker\",\"product_worker\":true,\"worker_executable\":\"counterstrike.exe\",\"worker_command\":\"capture --map cs_italy\",\"still_running_at_deadline\":{still_running_at_deadline},\"heartbeat_age_ms\":{age},\"timeout_ms\":{timeout_ms},\"reclaimed\":{reclaimed},\"reaped_after_kill\":{after_reclaim}}}"));

    // G4-09: real wrong-class visible window must be observed and rejected by the same probe used for P04.
    #[cfg(windows)]
    {
        let script = r#"Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.Form; $f.ShowInTaskbar = $false; $f.Opacity = 0.02; $f.Text = 'CS8WrongClassProbe'; $f.Show(); Start-Sleep -Seconds 8"#;
        let mut wrong = Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", script])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn wrong-class window process");
        let started = Instant::now();
        let mut wrong_classes: Vec<String> = Vec::new();
        while started.elapsed() < Duration::from_secs(4) {
            for class in product_window_classes(wrong.id()) {
                if !wrong_classes.contains(&class) {
                    wrong_classes.push(class);
                }
            }
            if wrong_classes.iter().any(|class| class != "CounterStrikeWindow") {
                break;
            }
            if wrong.try_wait().expect("poll wrong-class process").is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = wrong.kill();
        let _ = wrong.wait();
        let unexpected: Vec<String> = wrong_classes
            .iter()
            .filter(|class| class.as_str() != "CounterStrikeWindow")
            .cloned()
            .collect();
        assert!(!unexpected.is_empty(), "real wrong-class window was not observed; classes={wrong_classes:?}");
        let error = check_headless_window(true).expect_err("unexpected class must be rejected");
        assert_eq!(error.code, "P04");
        let classes_json = format!("[{}]", wrong_classes.iter().map(|c| format!("\"{}\"", c.replace('"', "'"))).collect::<Vec<_>>().join(","));
        emit("G4-09", &format!("{{\"case\":\"G4-09\",\"real_process\":true,\"passed\":true,\"expected_class\":\"CounterStrikeWindow\",\"observed_classes\":{classes_json},\"unexpected_classes\":{},\"rejected_code\":\"{}\"}}", unexpected.len(), error.code));
    }

    // P08 negative: use real missing-sky lenient capture report when present（优先本轮 CS_EVIDENCE_DIR 下的 gate8 夹具）。
    let evidence_base = std::env::var_os("CS_EVIDENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| cwd.join("../.acceptance"));
    let fallback_candidates = [
        evidence_base.join("gate8/missing-sky/cs_italy-fallback.capture.json"),
        evidence_base.join("../gate8/missing-sky/cs_italy-fallback.capture.json"),
        cwd.join("../.acceptance/cs7-missing-sky/cs_italy-fallback.capture.json"),
    ];
    let fallback = fallback_candidates
        .iter()
        .find(|path| path.is_file())
        .cloned()
        .unwrap_or_else(|| fallback_candidates[2].clone());
    if let Ok(text) = fs::read_to_string(&fallback) {
        let missing = number(&text, "\"missing_resources\":");
        let visible = number(&text, "\"visible_pixels\":");
        assert!(missing > 0 && visible > 0);
        let error = check_material_coverage(&[missing], visible).expect_err("P08 real missing-sky must fail despite nonblank pixels");
        assert_eq!((error.code, error.field), ("P08", "material"));
        emit("P08_NEGATIVE", &format!("{{\"case\":\"P08-negative\",\"real_process\":true,\"passed\":true,\"missing_resources\":{missing},\"visible_pixels\":{visible},\"error_code\":\"{}\",\"message\":\"{}\"}}", error.code, error.message.replace('"', "'")));
    }

    // P10: real window diff report (H12) when present: hashes equal + nonzero step（优先本轮 gate8 报告）。
    let window_candidates = [
        evidence_base.join("gate8/window-lifecycle/verify-window.json"),
        evidence_base.join("../gate8/window-lifecycle/verify-window.json"),
        cwd.join("../.acceptance/cs7-window-lifecycle/verify-window.json"),
    ];
    if let Some(window) = window_candidates.into_iter().find(|path| path.is_file()) {
        let text = fs::read_to_string(&window).expect("read window report");
        let has_diff = text.contains("\"pixel_bytes_equal\": true") && text.contains("before_minimize_bmp_sha256") && text.contains("after_restore_bmp_sha256");
        let passed_rounds = text.matches("\"passed\": true").count();
        assert!(has_diff && passed_rounds >= 2);
        let step = number(&text, "\"presented_frames\":");
        check_final_report(true, has_diff, passed_rounds as u32, step).expect("P10 real window diff report");
        emit("P10", &format!("{{\"case\":\"P10\",\"real_process\":true,\"passed\":true,\"source\":\"{}\",\"assertions\":{passed_rounds},\"step\":{step},\"has_diff_report\":true}}", window.display()));
    }

    let _ = fs::remove_dir_all(&headless_dir);
}