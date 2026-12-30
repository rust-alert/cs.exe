/**
 * 通用产品包装：把子命令直接转交给 `cs-game` 的 `counterstrike` 二进制。
 * 不在这里实现第二套安装发现、资源解析或运行逻辑。
 */

import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
let args = process.argv.slice(2);
const release = args.includes("--release");
args = args.filter((arg) => arg !== "--release");
const cargoArgs = [
    "run",
    ...(release ? ["--release"] : []),
    "-p",
    "cs-game",
    "--features",
    "dx12",
    "--",
    ...args,
];
const result = spawnSync("cargo", cargoArgs, {
    cwd: root,
    stdio: "inherit",
    windowsHide: false,
});
if (result.error) {
    console.error(result.error.message);
    process.exit(1);
}
process.exit(result.status ?? 1);