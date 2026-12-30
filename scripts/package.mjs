/**
 * 生成独立发布目录，不依赖源码树、Cargo 或编译缓存即可运行。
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
if (!existsSync(exe)) {
    console.error(`缺少 release 二进制：${exe}；请先运行 cargo build --release -p cs-game --features dx12 --locked`);
    process.exit(1);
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
const sha256 = createHash("sha256").update(bytes).digest("hex");
writeFileSync(path.join(out, "SHA256SUMS.txt"), `${sha256}  counterstrike.exe\n`);
const manifest = {
    name: pkg.name,
    version: pkg.version ?? "0.1.0",
    platform: process.platform,
    arch: process.arch,
    binary: "counterstrike.exe",
    sha256,
    bytes: bytes.length,
    entrypoint: "counterstrike.exe doctor --path <Half-Life 安装根>",
    selfContained: true,
};
writeFileSync(path.join(out, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
writeFileSync(
    path.join(out, "README.txt"),
    "CounterStrike 独立发布包\n\n" +
        "直接运行 counterstrike.exe，不读取源码树，不调用 Cargo。\n" +
        "示例：counterstrike.exe doctor --path \"D:\\SteamLibrary\\steamapps\\common\\Half-Life\"\n" +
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
        zipSha256 = createHash("sha256").update(readFileSync(zipPath)).digest("hex");
        writeFileSync(path.join(out, "PACKAGE.json"), JSON.stringify({ zip: path.basename(zipPath), zipSha256 }, null, 2) + "\n");
    } else {
        zipPath = null;
    }
}
console.log(JSON.stringify({ out, sha256, bytes: bytes.length, binary: staged, zip: zipPath, zipSha256 }));