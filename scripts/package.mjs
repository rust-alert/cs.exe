/**
 * 从干净提交生成独立发布目录，不依赖源码树、Cargo 或编译缓存即可运行。
 *
 * 用法：cargo build --release -p cs-game --features dx12 --locked
 *       node scripts/package.mjs [--out <dir>]
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const targetDir = process.env.CARGO_TARGET_DIR
    ? path.join(process.env.CARGO_TARGET_DIR, "release")
    : path.join(root, "target", "release");
const exe = path.join(targetDir, "counterstrike.exe");
function fail(message) {
    console.error(`package: ${message}`);
    process.exit(1);
}
function git(args) {
    const result = spawnSync("git", ["-C", root, ...args], { encoding: "utf8" });
    if (result.status !== 0) {
        fail(`git ${args.join(" ")} failed: ${(result.stderr || result.stdout || "").trim()}`);
    }
    return result.stdout.trim();
}
function sha256(data) {
    return createHash("sha256").update(data).digest("hex");
}
if (!existsSync(exe)) {
    fail(`缺少 release 二进制：${exe}；请先运行 cargo build --release -p cs-game --features dx12 --locked`);
}
const worktree = git(["status", "--porcelain"]);
if (worktree.length > 0) {
    fail(`工作树不干净，拒绝生成正式包：\n${worktree}`);
}
const head = git(["rev-parse", "HEAD"]);
const manifestText = readFileSync(path.join(root, "Cargo.toml"), "utf8");
const pinLine = manifestText.split(/\r?\n/).find((line) => line.trim().startsWith("sparkle-renderer"));
const boostPin = pinLine?.match(/rev\s*=\s*"([0-9a-f]{40})"/)?.[1];
if (!boostPin) {
    fail("无法从工作区 Cargo.toml 读取 Boost 固定修订");
}
const identityRun = spawnSync(exe, ["identity"], { encoding: "utf8" });
if (identityRun.status !== 0) {
    fail(`无法读取二进制构建身份：${(identityRun.stderr || identityRun.stdout || "").trim()}`);
}
let identity;
try {
    identity = JSON.parse(identityRun.stdout.trim());
} catch (error) {
    fail(`identity 输出不是合法 JSON：${error.message}`);
}
const hex40 = /^[0-9a-f]{40}$/;
const hex64 = /^[0-9a-f]{64}$/;
if (identity.worktree_dirty !== false) {
    fail("二进制记录的工作树为 dirty，拒绝生成正式包");
}
if (!hex40.test(identity.product_commit ?? "") || identity.product_commit !== head) {
    fail(`二进制提交 ${identity.product_commit} 与当前 HEAD ${head} 不一致，拒绝使用旧产物`);
}
if (identity.boost_rev !== boostPin) {
    fail(`二进制 Boost 修订 ${identity.boost_rev} 与 Cargo.toml 固定修订 ${boostPin} 不一致`);
}
if (!hex64.test(identity.source_tree_sha256 ?? "") || !hex64.test(identity.cargo_lock_sha256 ?? "")) {
    fail("二进制缺少有效源码树或 Cargo.lock 摘要");
}
for (const field of ["features", "target", "rustc_version"]) {
    if (typeof identity[field] !== "string" || identity[field].length === 0 || identity[field] === "unknown") {
        fail(`二进制身份字段 ${field} 无效`);
    }
}
if (!String(identity.features).split(",").includes("dx12")) {
    fail(`发布二进制必须以 dx12 特性构建，实际 features=${identity.features}`);
}
let outArg;
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--out") outArg = argv[++i];
}
const pkg = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8"));
const out = path.resolve(outArg ?? path.join(root, "dist", "counterstrike-win-x64"));
mkdirSync(out, { recursive: true });
const staged = path.join(out, "counterstrike.exe");
copyFileSync(exe, staged);
const bytes = readFileSync(staged);
const binarySha = sha256(bytes);
if (identity.binary_sha256 !== binarySha) {
    fail(`identity 二进制摘要 ${identity.binary_sha256} 与打包文件 ${binarySha} 不一致`);
}
writeFileSync(path.join(out, "SHA256SUMS.txt"), `${binarySha}  counterstrike.exe\n`);
const manifest = {
    name: pkg.name,
    version: pkg.version ?? "0.1.0",
    platform: process.platform,
    arch: process.arch,
    binary: "counterstrike.exe",
    sha256: binarySha,
    bytes: bytes.length,
    entrypoint: "counterstrike.exe doctor --path <Half-Life 安装根>",
    selfContained: true,
    build: identity,
};
writeFileSync(path.join(out, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
writeFileSync(
    path.join(out, "README.txt"),
    "CounterStrike 独立发布包\n\n" +
        "直接运行 counterstrike.exe，不读取源码树，不调用 Cargo。\n" +
        "示例：counterstrike.exe identity\n" +
        "      counterstrike.exe doctor --path \"D:\\SteamLibrary\\steamapps\\common\\Half-Life\"\n" +
        "      counterstrike.exe capture --path <Half-Life 安装根> --map cs_italy --out italy.png\n" +
        "SHA256 见 SHA256SUMS.txt 与 manifest.json。\n",
);
let zipPath = null;
let zipSha256 = null;
if (process.platform === "win32") {
    zipPath = path.join(path.dirname(out), `${path.basename(out)}.zip`);
    const script =
        "Compress-Archive -Path (Join-Path $env:CS_PACK_DIR '*') -DestinationPath $env:CS_PACK_ZIP -Force";
    const result = spawnSync(
        "powershell",
        ["-NoProfile", "-NonInteractive", "-Command", script],
        { env: { ...process.env, CS_PACK_DIR: out, CS_PACK_ZIP: zipPath }, encoding: "utf8" },
    );
    if (result.status === 0 && existsSync(zipPath)) {
        zipSha256 = sha256(readFileSync(zipPath));
        writeFileSync(path.join(out, "PACKAGE.json"), JSON.stringify({ zip: path.basename(zipPath), zipSha256 }, null, 2) + "\n");
    } else {
        zipPath = null;
    }
}
console.log(JSON.stringify({ out, sha256: binarySha, bytes: bytes.length, binary: staged, zip: zipPath, zipSha256, build: identity }));
