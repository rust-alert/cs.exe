# CounterStrike

GoldSrc / Counter-Strike 兼容运行时的独立仓库。当前阶段以用户自有 Half-Life / Counter-Strike 安装为只读内容来源，目标是消费 `boost.rs` 的 Sparkle 公共运行时、三维场景和无头验收能力。

本仓库不是引擎，也不附带或重新分发任何商业地图、纹理、音频或模型资源。没有合法安装时，验证命令直接失败，不会用空场景或默认素材冒充成功。

## 身份

- Rust 二进制：`counterstrike`
- npm 包：`@game-gpt/counterstrike`
- 开发分支：`dev`
- Sparkle 上游：`Cargo.toml` 中固定到单一 Git 修订

## 开发命令

```bash
cargo metadata --frozen --format-version 1
cargo build --workspace --locked
cargo test --workspace --locked
node --check scripts/launch.mjs
```

## 产品命令

```bash
pnpm doctor
pnpm inspect -- --path "<Half-Life 安装根>" --map cs_italy
pnpm validate -- --path "<Half-Life 安装根>" --map cs_italy
pnpm report -- --path "<Half-Life 安装根>" --map cs_italy --steps 600
pnpm capture -- --path "<Half-Life 安装根>" --map cs_italy --out "<输出.png>"
pnpm launch -- --path "<Half-Life 安装根>" --map cs_italy
```

`--path` 指向包含 `hl.exe`、`cstrike/` 和 `valve/gfx/palette.lmp` 的安装根。未给出时读取 `CS_CONTENT` 或本机 Steam 库。`launch` 打开真实桌面窗口并用 Sparkle Runtime 固定步推进相机，场景经 Sparkle DX12 渲染后通过原生 DXGI flip-model 交换链呈现（`present_mode="dxgi-swapchain"`，不使用 GDI 像素搬运）；`--frames <n>` 可让自动化冒烟在 n 个 tick 后正常退出。`capture` 经 Sparkle DX12 三维渲染输出颜色、对象 ID、深度 PNG 与 `capture.json`。

WAD3 纹理使用每个 mip 纹理内嵌的调色板解码，WAD2 才回退到 `gfx/palette.lmp`。CS-H 三维夹具证据可用 `CS_EVIDENCE_DIR=<目录>` 运行验收 crate 的 DX12 测试重新生成。

## 边界

- `cs-assets` 只读取安装、BSP v30、WAD2/WAD3 和调色板，不依赖窗口、GPU 或渲染顶点类型。
- `cs-scene` 只做资源身份、场景装配和覆盖报告。
- `cs-runtime` 的权威状态由 Sparkle Runtime 固定步推进；桌面与无头路径共用这一状态。
- 所有阶段以源码、锁定构建、测试输出和可复查报告判断，不以目录存在或截图数量判断。