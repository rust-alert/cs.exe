/**
 * 缺一面天空 TGA 的端到端进程夹具：在临时安装目录用真实 cs_italy 与其余资源搭出
 * "只缺 greendn.tga" 的安装，调用发布二进制验证 strict 拒绝、lenient 诊断与回退 capture。
 *
 * 用法：node scripts/verify-missing-sky.mjs [--map-root <Half-Life>]
 */
import { spawnSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const argv = process.argv.slice(2);
let mapRoot = "D:\\SteamLibrary\\steamapps\\common\\Half-Life";
for (let i = 0; i < argv.length; i++) if (argv[i] === "--map-root") mapRoot = argv[++i];
const exe = process.env.CS_EXE
    ? path.resolve(process.env.CS_EXE)
    : path.join(root, "dist", "counterstrike-win-x64", "counterstrike.exe");
const tempRoot = process.env.CS_MISSING_SKY_TEMP
    ? path.resolve(process.env.CS_MISSING_SKY_TEMP)
    : path.resolve(root, "..", ".acceptance", "cs7-missing-sky");
if (!existsSync(exe)) throw new Error(`缺少发布二进制：${exe}`);
if (existsSync(tempRoot)) rmSync(tempRoot, { recursive: true, force: true });
mkdirSync(path.join(tempRoot, "cstrike", "gfx", "env"), { recursive: true });
writeFileSync(path.join(tempRoot, "hl.exe"), "placeholder");
symlinkSync(path.join(mapRoot, "valve"), path.join(tempRoot, "valve"), "junction");
symlinkSync(path.join(mapRoot, "cstrike", "maps"), path.join(tempRoot, "cstrike", "maps"), "junction");
for (const name of readdirSync(path.join(mapRoot, "cstrike"))) {
    if (name.toLowerCase().endsWith(".wad")) {
        copyFileSync(path.join(mapRoot, "cstrike", name), path.join(tempRoot, "cstrike", name));
    }
}
const envSource = path.join(mapRoot, "cstrike", "gfx", "env");
for (const name of readdirSync(envSource)) {
    if (name.toLowerCase() === "greendn.tga") continue;
    copyFileSync(path.join(envSource, name), path.join(tempRoot, "cstrike", "gfx", "env", name));
}
const outPng = path.join(tempRoot, "cs_italy-fallback.png");
const run = (args) => {
    const r = spawnSync(exe, args, { cwd: tempRoot, encoding: "utf8", timeout: 120000 });
    return { status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "" };
};
const inspect = run(["inspect", "--path", tempRoot, "--map", "cs_italy", "--lenient"]);
const inspectJson = JSON.parse(inspect.stdout);
const validate = run(["validate", "--path", tempRoot, "--map", "cs_italy"]);
const strictCapture = run(["capture", "--path", tempRoot, "--map", "cs_italy", "--out", path.join(tempRoot, "must-not-pass.png")]);
const capture = run(["capture", "--path", tempRoot, "--map", "cs_italy", "--lenient", "--out", outPng]);
const captureJson = capture.status === 0 ? JSON.parse(capture.stdout) : null;
const issues = inspectJson.scene?.issues ?? [];
const missingIssue = issues.find((i) => i.code === "missing_sky_texture");
const checks = {
    inspect_exit_0: inspect.status === 0,
    missing_resources_1: inspectJson.scene?.asset_report?.missing_resources === 1,
    sky_directions_present_5: inspectJson.scene?.asset_report?.sky_texture_directions_present === 5,
    missing_issue_names_greendn: Boolean(missingIssue && String(missingIssue.message).includes("greendn.tga")),
    validate_strict_nonzero: validate.status !== 0 && (validate.stderr ?? "").includes("missing=1"),
    capture_strict_nonzero: strictCapture.status !== 0,
    capture_lenient_exit_0: capture.status === 0,
    capture_reports_missing_1: captureJson?.scene?.asset_report?.missing_resources === 1,
    capture_reports_directions_5: captureJson?.scene?.asset_report?.sky_texture_directions_present === 5,
    capture_png_exists: existsSync(outPng),
};
const report = {
    schema: "counterstrike.missing-sky-verify/v1",
    exe,
    mapRoot,
    tempRoot,
    passed: Object.values(checks).every(Boolean),
    checks,
    validate: { status: validate.status, stderr: validate.stderr.slice(0, 300) },
    strict_capture: { status: strictCapture.status, stderr: strictCapture.stderr.slice(0, 300) },
    capture: { status: capture.status, png: outPng },
};
writeFileSync(path.join(tempRoot, "verify-missing-sky.json"), JSON.stringify(report, null, 2) + "\n");
console.log(JSON.stringify(report));
process.exit(report.passed ? 0 : 1);