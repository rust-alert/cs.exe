/**
 * 独立发布包验证：解压 ZIP 到临时目录，脱离源码树与 Cargo，在仅含 Windows 系统目录的
 * PATH 下执行 doctor / capture / launch / 失败反例，并写出 verify-report.json。
 *
 * 用法：node scripts/verify-install.mjs [--map-root <Half-Life>] [--zip <zip>]
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const argv = process.argv.slice(2);
let mapRoot = "D:\\SteamLibrary\\steamapps\\common\\Half-Life";
let zipPath = path.join(root, "dist", "counterstrike-win-x64.zip");
for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--map-root") mapRoot = argv[++i];
    if (argv[i] === "--zip") zipPath = path.resolve(argv[++i]);
}
if (!existsSync(zipPath)) {
    console.error(`缺少发布 ZIP：${zipPath}`);
    process.exit(1);
}
const tempRoot = process.env.CS_VERIFY_TEMP
    ? path.resolve(process.env.CS_VERIFY_TEMP)
    : path.resolve(root, "..", ".acceptance", "cs7-install-verify");
if (existsSync(tempRoot)) rmSync(tempRoot, { recursive: true, force: true });
mkdirSync(tempRoot, { recursive: true });
const extract = spawnSync(
    "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
    ["-NoProfile", "-NonInteractive", "-Command", "Expand-Archive -LiteralPath $env:CS_ZIP -DestinationPath $env:CS_OUT"],
    { env: { ...process.env, CS_ZIP: zipPath, CS_OUT: tempRoot }, encoding: "utf8" },
);
if (extract.status !== 0) {
    console.error(extract.stderr || "解压失败");
    process.exit(1);
}
const exe = path.join(tempRoot, "counterstrike.exe");
const manifest = JSON.parse(readFileSync(path.join(tempRoot, "manifest.json"), "utf8"));
const sha256 = createHash("sha256").update(readFileSync(exe)).digest("hex");
const cleanPath = "C:\\Windows\\System32;C:\\Windows";
const baseEnv = { ...process.env, PATH: cleanPath, Path: cleanPath };
const run = (args) => {
    const r = spawnSync(exe, args, { cwd: tempRoot, env: baseEnv, encoding: "utf8", timeout: 120000 });
    return { args, status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "" };
};
const checks = [];
const record = (name, passed, detail) => checks.push({ name, passed, ...detail });
record("sha256_matches_manifest", sha256 === manifest.sha256, { sha256, manifest: manifest.sha256 });

const doctor = run(["doctor", "--path", mapRoot]);
record("doctor", doctor.status === 0 && doctor.stdout.includes("\"command\":\"doctor\""), { status: doctor.status, stderr: doctor.stderr.slice(0, 300) });

const captureOut = path.join(tempRoot, "italy.png");
const capture = run(["capture", "--path", mapRoot, "--map", "cs_italy", "--out", captureOut]);
record("capture_italy", capture.status === 0 && existsSync(captureOut), { status: capture.status, png: captureOut, stderr: capture.stderr.slice(0, 300) });

const unknown = run(["not-a-command"]);
record("unknown_command_exit_2", unknown.status === 2 && unknown.stderr.includes("未知命令"), { status: unknown.status, stderr: unknown.stderr.slice(0, 200) });

const missing = run(["inspect", "--path", "Z:\\definitely-missing-half-life"]);
record("missing_install_exit_nonzero", missing.status === 1, { status: missing.status, stderr: missing.stderr.slice(0, 200) });

const help = run(["--help"]);
record("help", help.status === 0 && help.stdout.includes("counterstrike report"), { status: help.status });

const rounds = [];
for (const map of ["cs_italy", "cs_747"]) {
    const r = run(["launch", "--path", mapRoot, "--map", map, "--frames", "2"]);
    rounds.push({ map, status: r.status, stderr: r.stderr.slice(0, 200) });
}
record("two_launch_rounds", rounds.every((r) => r.status === 0), { rounds });

const report = {
    schema: "counterstrike.install-verify/v1",
    zip: zipPath,
    exe: sha256,
    path: cleanPath,
    mapRoot,
    passed: checks.every((c) => c.passed),
    checks,
};
writeFileSync(path.join(tempRoot, "verify-report.json"), JSON.stringify(report, null, 2) + "\n");
console.log(JSON.stringify(report));
process.exit(report.passed ? 0 : 1);