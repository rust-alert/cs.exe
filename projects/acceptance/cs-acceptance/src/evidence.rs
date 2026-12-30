//! CS7 P01–P10 证据门：独立于渲染器的纯判定，任一条失败都给出稳定字段名与步号。
//!
//! 产品验收输出与测试可对同一份证据目录调用这些规则，避免"非黑像素/报告存在即通过"。

use std::fmt;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceError {
    pub code: &'static str,
    pub field: &'static str,
    pub step: Option<u64>,
    pub message: String,
}

impl EvidenceError {
    pub fn new(code: &'static str, field: &'static str, step: Option<u64>, message: impl Into<String>) -> Self {
        Self { code, field, step, message: message.into() }
    }
}

impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.step {
            Some(step) => write!(f, "{} [{}] step {}: {}", self.code, self.field, step, self.message),
            None => write!(f, "{} [{}]: {}", self.code, self.field, self.message),
        }
    }
}

impl std::error::Error for EvidenceError {}

/// P01：报告/清单声明的退出码必须与真实进程退出码一致；成功也不能掩盖失败报告。
pub fn check_exit_consistency(
    report_passed: bool,
    report_exit_code: Option<i32>,
    process_exit_code: i32,
) -> Result<(), EvidenceError> {
    if !report_passed && process_exit_code == 0 {
        return Err(EvidenceError::new(
            "P01", "exit_code", None,
            "report passed=false but process exited 0",
        ));
    }
    match report_exit_code {
        Some(code) if code == process_exit_code => Ok(()),
        Some(code) => Err(EvidenceError::new(
            "P01", "exit_code", None,
            format!("report exit_code {code} != process exit_code {process_exit_code}"),
        )),
        None => Err(EvidenceError::new("P01", "exit_code", None, "report exit_code missing")),
    }
}

/// P02：零断言不能被记为通过。
pub fn check_assertions(assertions: u32, passed: bool) -> Result<(), EvidenceError> {
    if passed && assertions == 0 {
        return Err(EvidenceError::new("P02", "assertions", None, "passed with zero assertions"));
    }
    Ok(())
}

/// P03：场景从未提交时不能把空帧当作执行成功。
pub fn check_scenario_executed(frames_run: u64, committed_steps: u64) -> Result<(), EvidenceError> {
    if frames_run == 0 || committed_steps == 0 {
        return Err(EvidenceError::new(
            "P03", "scenario", Some(committed_steps),
            format!("scenario not executed: frames_run={frames_run} committed_steps={committed_steps}"),
        ));
    }
    Ok(())
}

/// P04：Headless 场景下若外部观察到窗口，报告必须失败并指出该事实。
pub fn check_headless_window(window_observed: bool) -> Result<(), EvidenceError> {
    if window_observed {
        return Err(EvidenceError::new("P04", "window", None, "headless run created a visible window"));
    }
    Ok(())
}

/// P05：worker 超过截止时间必须先回收，且证据中记录超时与回收结果。
pub fn check_worker_timeout(
    heartbeat_age_ms: u64,
    timeout_ms: u64,
    reclaimed: bool,
) -> Result<(), EvidenceError> {
    if heartbeat_age_ms > timeout_ms && !reclaimed {
        return Err(EvidenceError::new(
            "P05", "worker.timeout_ms", None,
            format!("heartbeat age {heartbeat_age_ms}ms exceeded timeout {timeout_ms}ms and worker was not reclaimed"),
        ));
    }
    Ok(())
}

/// P06：证据清单要求的文件必须真实存在且非空，缺哪个就报哪个文件名。
pub fn check_required_files(root: &Path, required: &[&str]) -> Result<(), EvidenceError> {
    for name in required {
        let path = root.join(name);
        match std::fs::metadata(&path) {
            Ok(meta) if meta.len() > 0 => {}
            Ok(_) => return Err(EvidenceError::new("P06", "evidence_file", None, format!("evidence file is empty: {name}"))),
            Err(_) => return Err(EvidenceError::new("P06", "evidence_file", None, format!("evidence file missing: {name}"))),
        }
    }
    Ok(())
}

/// P07：全清屏（没有任何非背景像素）不得按成功放行。
pub fn check_not_all_clear(non_background_pixels: u64, total_pixels: u64) -> Result<(), EvidenceError> {
    if total_pixels == 0 || non_background_pixels == 0 {
        return Err(EvidenceError::new("P07", "pixels", None, "all-clear or empty frame"));
    }
    Ok(())
}

/// P08：材质缺失时，即使画面有非黑像素也必须失败；错误列出缺失材质和像素数。
pub fn check_material_coverage(
    missing_materials: &[u64],
    visible_pixels: u64,
) -> Result<(), EvidenceError> {
    if !missing_materials.is_empty() {
        return Err(EvidenceError::new(
            "P08", "material", None,
            format!("missing materials {missing_materials:?} while non-background pixels={visible_pixels}; non-black pixels cannot waive material loss"),
        ));
    }
    Ok(())
}

/// P09：相机逻辑步与画面证据步必须一致，失败必须带精确步号与字段名。
pub fn check_camera_frame_step(camera_step: u64, frame_step: u64) -> Result<(), EvidenceError> {
    if camera_step != frame_step {
        return Err(EvidenceError::new(
            "P09", "camera_step", Some(camera_step),
            format!("camera_step={camera_step} does not match frame_step={frame_step}"),
        ));
    }
    Ok(())
}

/// P10：失败报告不得缺少最终差异结论，且通过结论必须带断言数与步号。
pub fn check_final_report(passed: bool, has_diff_report: bool, assertions: u32, step: u64) -> Result<(), EvidenceError> {
    if !has_diff_report {
        return Err(EvidenceError::new("P10", "diff_report", Some(step), "diff-report missing"));
    }
    if passed && (assertions == 0 || step == 0) {
        return Err(EvidenceError::new("P10", "final_report", Some(step), "passed report must include assertions and nonzero step"));
    }
    Ok(())
}