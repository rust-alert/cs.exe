/**
 * `pnpm launch`：发现本机 Half-Life 安装并启动正式 counterstrike 入口。
 *
 * pnpm launch
 * pnpm launch -- --path <Half-Life 安装根>
 * pnpm launch -- --release
 */

import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function fail(message) {
    console.error(message);
    process.exit(1);
}

function run(command, args) {
    const result = spawnSync(command, args, {
        cwd: root,
        stdio: "inherit",
        windowsHide: false,
    });
    if (result.error) {
        fail(result.error.message);
    }
    process.exit(result.status ?? 1);
}

function parseArgs(argv) {
    let install;
    let release = false;
    let map;
    let frames;
    for (let i = 0; i < argv.length; i++) {
        const arg = argv[i];
        if (arg === "--") continue;
        if (arg === "--release") {
            release = true;
            continue;
        }
        if (arg === "--path" || arg === "-p") {
            install = argv[++i];
            continue;
        }
        if (arg.startsWith("--path=")) {
            install = arg.slice("--path=".length);
            continue;
        }
        if (arg === "--map") {
            map = argv[++i];
            continue;
        }
        if (arg.startsWith("--map=")) {
            map = arg.slice("--map=".length);
            continue;
        }
        if (arg === "--frames") {
            frames = argv[++i];
            continue;
        }
        if (arg.startsWith("--frames=")) {
            frames = arg.slice("--frames=".length);
            continue;
        }
        fail(`未知参数：${arg}`);
    }
    if (install !== undefined && !install.trim()) {
        fail("`--path` 不能为空。");
    }
    if (frames !== undefined && !/^\d+$/.test(frames)) {
        fail("`--frames` 必须是非负整数。");
    }
    return { install: install?.trim(), release, map: map?.trim(), frames };
}

function isHalfLifeRoot(dir) {
    return (
        existsSync(path.join(dir, "hl.exe")) &&
        existsSync(path.join(dir, "cstrike")) &&
        existsSync(path.join(dir, "valve", "gfx", "palette.lmp"))
    );
}

function decodeReg(buffer) {
    const utf16 = buffer.toString("utf16le");
    if (utf16.includes("SteamPath")) return utf16;
    return buffer.toString("utf8");
}

function steamRoots() {
    const roots = [];
    if (process.platform === "win32") {
        try {
            const out = execFileSync(
                "reg",
                ["query", "HKCU\\Software\\Valve\\Steam", "/v", "SteamPath"],
                { windowsHide: true },
            );
            const match = decodeReg(out).match(/SteamPath\s+REG_\w+\s+(\S.*)/);
            if (match) roots.push(match[1].trim());
        } catch {
            /* 未安装 Steam */
        }
        for (const key of ["ProgramFiles(x86)", "ProgramFiles"]) {
            const base = process.env[key];
            if (base) roots.push(path.join(base, "Steam"));
        }
    }
    return roots;
}

function libraryRoots(steamRoot) {
    const libs = [steamRoot];
    for (const vdf of [
        path.join(steamRoot, "steamapps", "libraryfolders.vdf"),
        path.join(steamRoot, "config", "libraryfolders.vdf"),
    ]) {
        if (!existsSync(vdf)) continue;
        const text = readFileSync(vdf, "utf8");
        for (const match of text.matchAll(/"path"\s+"([^"]+)"/g)) {
            libs.push(match[1].replace(/\\\\/g, "\\"));
        }
    }
    return libs;
}

function discoverHalfLife() {
    const seen = new Set();
    for (const steam of steamRoots()) {
        for (const lib of libraryRoots(steam)) {
            const install = path.join(lib, "steamapps", "common", "Half-Life");
            const key = path.resolve(install).toLowerCase();
            if (seen.has(key)) continue;
            seen.add(key);
            if (isHalfLifeRoot(install)) return path.resolve(install);
        }
    }
    return null;
}

function main() {
    const { install: given, release, map, frames } = parseArgs(process.argv.slice(2));
    const install = given ?? process.env.CS_CONTENT ?? discoverHalfLife();
    if (!install) {
        fail(
            "没有找到本机 Half-Life（hl.exe + cstrike）。请安装 Steam 版，或执行：pnpm launch -- --path <安装根>",
        );
    }
    if (!isHalfLifeRoot(install)) {
        fail(`不是 Half-Life 安装根：${install}`);
    }
    console.log(`pnpm launch：Half-Life 安装根 ${install}`);
    const cargoArgs = [
        "run",
        ...(release ? ["--release"] : []),
        "-p",
        "cs-game",
        "--features",
        "dx12",
        "--",
        "launch",
        "--path",
        install,
        ...(map ? ["--map", map] : []),
        ...(frames !== undefined ? ["--frames", frames] : []),
    ];
    run("cargo", cargoArgs);
}

main();