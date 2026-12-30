/**
 * 汇总独立安装、缺面天空和外部窗口生命周期三份真实进程报告，生成 H01–H10 命名矩阵。
 * 不伪造结果：每项只读取子脚本实际退出码与报告字段。
 */
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const outDir = path.resolve(process.env.CS_H_REPORT_DIR ?? path.join(root, "..", ".acceptance", "cs7-h-matrix"));
mkdirSync(outDir, { recursive: true });
const runNode = (script) => {
    const r = spawnSync(process.execPath, [path.join(root, "scripts", script)], { cwd: root, encoding: "utf8", timeout: 300000 });
    return { status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "" };
};
const installRun = runNode("verify-install.mjs");
const skyRun = runNode("verify-missing-sky.mjs");
const winRun = spawnSync(
    "pwsh",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", path.join(root, "scripts", "verify-window-lifecycle.ps1")],
    { cwd: root, encoding: "utf8", timeout: 300000 },
);
const msiRun = spawnSync(
    "pwsh",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", path.join(root, "scripts", "verify-msi.ps1")],
    { cwd: root, encoding: "utf8", timeout: 300000 },
);
const installPath = path.join(root, "..", ".acceptance", "cs7-install-verify", "verify-report.json");
const skyPath = path.join(root, "..", ".acceptance", "cs7-missing-sky", "verify-missing-sky.json");
const winPath = path.join(root, "..", ".acceptance", "cs7-window-lifecycle", "verify-window.json");
const msiPath = path.join(root, "..", ".acceptance", "cs7-msi-verify", "verify-msi.json");
const readJson = (p) => JSON.parse(readFileSync(p, "utf8").replace(/^\uFEFF/, ""));
const install = readJson(installPath);
const sky = readJson(skyPath);
const win = readJson(winPath);
const msi = readJson(msiPath);
const ic = Object.fromEntries(install.checks.map((c) => [c.name, c]));
const rounds = win.rounds ?? [];
const allRounds = (fn) => rounds.length === 2 && rounds.every(fn);
const cases = [
    ["H01", "独立目录启动不依赖源码树", install.passed && ic.sha256_matches_manifest?.passed && ic.doctor?.passed, installPath],
    ["H02", "脱离 PATH/Cargo 的进程环境", install.path === "C:\\Windows\\System32;C:\\Windows" && install.passed, installPath],
    ["H03", "独立进程运行 capture", ic.capture_italy?.passed && sky.checks?.capture_lenient_exit_0 && sky.checks?.capture_png_exists, skyPath],
    ["H04", "命令行参数错误非零且可读", ic.unknown_command_exit_2?.passed && ic.missing_install_exit_nonzero?.passed && ic.help?.passed, installPath],
    ["H05", "缺失内容具体资源诊断", sky.checks?.missing_issue_names_greendn && sky.checks?.validate_strict_nonzero, skyPath],
    ["H06", "真实窗口创建与外部 resize", allRounds((r) => r.alive_after_create && r.alive_after_resize && r.summary_size_matches_client && r.resize_rebuilds >= 1 && r.passed), winPath],
    ["H07", "焦点消息后进程保持并继续", allRounds((r) => r.alive_after_kill_focus && r.alive_after_set_focus), winPath],
    ["H08", "最小化期间零呈现", allRounds((r) => r.iconic_when_minimized && r.alive_when_minimized && r.minimized_poll_ticks > 0 && r.minimized_presented_frames === 0), winPath],
    ["H09", "恢复后继续呈现且尺寸一致", allRounds((r) => r.iconic_after_restore === false && r.alive_after_restore && r.presented_after_resume >= 1 && r.presented_frames >= 3 && r.summary_size_matches_client), winPath],
    ["H12", "恢复前后客户区逐像素一致", allRounds((r) => r.pixel_bytes_equal === true && r.capture_non_blank === true && r.before_minimize_bmp_sha256 === r.after_restore_bmp_sha256), winPath],
    ["H10", "关闭退出与多轮进程隔离", allRounds((r) => r.exit_code === 0 && r.quit_reason_closed && r.passed) && ic.two_launch_rounds?.passed, winPath],
    ["H11", "MSI 安装、运行与卸载", msi.passed === true && msi.checks?.installed_capture_exit_0 === true && msi.checks?.installed_exe_removed_after_uninstall === true, msiPath],
];
const results = cases.map(([id, name, passed, evidence]) => ({ id, name, passed: Boolean(passed), evidence }));
const report = {
    schema: "counterstrike.h-matrix/v1",
    exe_sha256: install.exe,
    zip: install.zip,
    include_missing_sky: true,
    child_exit_codes: { install: installRun.status, missing_sky: skyRun.status, window: winRun.status, msi: msiRun.status },
    msi_sha256: msi.msi_sha256,
    passed: results.every((r) => r.passed) && [installRun, skyRun, winRun, msiRun].every((r) => r.status === 0),
    cases: results,
};
const reportPath = path.join(outDir, "verify-h-matrix.json");
writeFileSync(reportPath, JSON.stringify(report, null, 2) + "\n");
console.log(JSON.stringify(report));
process.exit(report.passed ? 0 : 1);