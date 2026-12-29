# CounterStrike L0–L5 验收报告（2026-12-29）

本报告对应《CounterStrike 独立化与 Sparkle 三维接入整改计划》最终复验。证据目录：`E:\spark 花火引擎\.acceptance\cs-evidence`；真实截图目录：`E:\spark 花火引擎\.acceptance\cs-capture`。临时源与目标目录均在 E 盘。

## 逐层结论

| 层级 | 结论 | 实测证据 |
|---|---|---|
| L0 源码恢复 | 通过 | 独立仓库 `E:\spark 花火引擎\CounterStrike`，分支 `dev`，`origin` 为 `https://github.com/rust-alert/cs.exe`，`dev` 已推送并跟踪 `origin/dev`；初始恢复提交 `6b34409`，本阶段改动随后提交。旧 Terraria 工作树保全在 `CounterStrike.terraria-legacy-795d0ec`（HEAD `795d0ec`），未作为依赖来源。 |
| L1 构建 | 通过 | `cargo metadata --frozen --format-version 1 --offline`、`cargo build --workspace --locked --offline` 均退出 0；workspace 6 个成员；所有 Sparkle 依赖固定到单一 Boost 修订 `73ab2c6368971c982b81cef76d5998cf19abeb78`；源码中 `SparkEngine`/`terraria` 残留为 0；`node --check scripts/launch.mjs`、`counterstrike.mjs` 退出 0。 |
| L2 运行时 | 通过 | `report --steps 600` 返回 `passed=true`：连续三次固定步摘要一致，30/60/144 Hz 显示组织下 600 步摘要一致，均为 `eye=[-21.5442,-3.4289,51.8306] yaw=0.08800 pitch=0.02200 grab=true exit=false captures=1 steps=600`。权威状态由 `cs-runtime` 的 Sparkle Runtime 固定步推进，桌面与验收共用同一 Runtime。 |
| L3 场景 | 通过 | 真实 `cs_italy`：`source_faces=8528`、`accepted_faces=7839`、`excluded_faces=689`、`missing_resources=0`、`unsupported_features=0`、`invalid_references=0`、`renderable_meshes=87`、`unclassified_faces=0`；严格 `validate` 通过。G01–G10 与资源生命周期测试通过；WAD3 改为读取每纹理内嵌调色板，修复全场景纹理彩噪。 |
| L4 图形 | 通过 | 真实 DX12：`hardware-backend-dx12`、`AMD Radeon 780M Graphics`。`capture cs_italy` 输出 1280×720 颜色图、对象 ID 图、深度图与 `cs_italy.capture.json`：`draw_calls=87`、`triangles=21038`、`visible_pixels=920374`、`identified_pixels=783463`。CS-H01–H15 渲染/拒绝用例与 H16–H18 生命周期用例通过；每例证据目录含 input、scene-report、resource-report、gpu-evidence、state-trajectory、expected、diff-report、actual.png、object-id.png、depth.png 与 harness `frame-0001.png`。 |
| L5 产品 | 通过 | `doctor`/`validate`/`report`/`capture`/`launch` 正式命令均退出 0；`pnpm launch -- --frames 5` 在自动发现安装下退出 0，窗口创建成功、`present_mode="dxgi-swapchain"`、`presented_frames=2`、`rendered_frames=1`、`full_readbacks=0`，推进 5 步；相机变化与窗口重绘均重新渲染并通过 DXGI flip-model 交换链 `Present`，不再调用 GDI `StretchDIBits`，且启动呈现路径不执行整帧颜色/对象 ID/深度 CPU 读回；`cs-evidence\launch-swapchain.json` 保存本次启动记录，`cs-evidence\launch-swapchain.png` 为从该原生窗口抓取的 976×579 实际呈现画面，显示真实街巷、建筑与路面。错误路径：不完整安装退出 1，未知参数退出 2。 |

## 测试与命令

- `cargo test --workspace --locked --offline --features cs-acceptance/dx12 --quiet`（设置 `CS_EVIDENCE_DIR`）退出 0；`cs-assets` 11（含多 style 块解析与按时间混合单测）、`cs-scene` 4、`cs-runtime` 4（含新增初始朝向）、`cs-acceptance` lifecycle 6、gpu_scene 12、geometry_g 4、`cs-game` present 投影/曝光 3 等全部通过。
- 产品证据文件：`doctor.json`、`validate.json`、`report.json`、`launch-1.json`…`launch-3.json`、`launch-swapchain.json`、`launch-swapchain.png`、`launch-cs_havana.json`、`launch-cs_747-animated.json`、`harness-manifest.json`、`gpu\CS-Hxx\*`、`lifecycle\CS-H1x\*`。
- 真实截图：`cs-capture\cs_italy.png`、`cs_italy.object-id.png`、`cs_italy.depth.png`、`cs_italy.capture.json`，以及多 style 地图 `cs-capture\cs_havana.*`、`cs-capture\cs_747.*`。

## 已知边界

- Boost `1655d3775` 为正式三维场景增加逐像素 Lightmap：`Scene3dGeometry.lightmap_uvs` 第二套 UV、`Scene3dMaterial.lightmap` 第二张 RGBA8 纹理（`t1` 线性采样），`scene.hlsl` 将其 RGB 按片元采样乘入着色，缺省绑定 1×1 白色纹理；新增 2×1 明暗 Lightmap GPU 回归测试验证逐像素调制与 alpha 不受影响。
- CounterStrike 的 `cs-assets` 现把每个 BSP 面的原始 RGB Lightmap 按纹理分桶 shelf-pack 到 512 宽的 RGBA 图集（显示伽马 1.8、曝光 1.15 直接烘入图集字节），顶点记录图集 UV，`cs-scene`/`SceneObject` 携带 Lightmap，`present` 传给 Sparkle 材质；全亮回退面写入 1×1 白色图块。真实 `cs_italy` 捕获 `visible_pixels=920374`、`identified_pixels=783463`，画面保持自然曝光。
- 真实地图已达到逐像素 Lightmap 采样；大面内部光照由 BSP 原始光照图逐像素决定，不再依赖顶点平均或逐顶点插值。`cs-assets` 现解析每个面的完整 style 块序列（各 style 连续存放 `w*h*3` 字节），按纹理桶保留各 style 的原始线性 RGBA 图集层；`MapLightmapAnimation::blend_rgba` 按 GoldSrc 标准 light style 0..=11 的 0.1 秒字符表（`'a'` 全灭、`'m'` 正常、`'z'` 约 2 倍）加权合成后再应用显示伽马与曝光，开关灯样式 32..=63 等离线默认点亮为 1。`SceneObject`/`present` 按世界时间合成图集，`launch` 检测到标准动画样式时每 0.1 秒步进重绘并沿原生交换链呈现。真实多 style `cs_havana`（styles 0/32/33，148 对象）严格 validate 与 1280×720 capture 通过；`cs_747`（含动画 styles 4/10）validate、capture 与 30 帧 launch 通过（`rendered_frames=30`、`full_readbacks=0`）；`cs_italy` 重构后捕获 PNG 与重构前 SHA-256 完全一致。未实现实时动态光源与服务器触发的开关灯事件；离线模式开关灯固定默认点亮。
- Boost `2b9c690cc` 增加原生交换链呈现：`Dx12Backend::create_swapchain` 创建 2 buffer、`FLIP_DISCARD`、`R8G8B8A8_UNORM` DXGI 交换链，`ResidentScene::present` 在 GPU 上 `CopyResource` 到当前 backbuffer、切回 `PRESENT` 后 `Present(1, 0)` 等待垂直同步，颜色目标恢复 `RENDER_TARGET`；隐藏窗口 GPU 回归测试连续呈现两帧并验证尺寸不匹配拒绝。Sparkle Harness `Dx12Scene3dRenderer::attach_swapchain` 把后续渲染帧接到窗口交换链；`launch.rs` 删除全部 GDI 绘图与像素搬运。
- Boost `73ab2c636` 为 Sparkle Harness 增加 `Dx12Scene3dRenderer::present_scene`：只提交渲染并在已挂接交换链上呈现，返回宽度、提交序号、绘制/实例/三角统计与未递增的读回序号；`readback_count()` 记录整帧读回次数，另加隐藏窗口 GPU 回归验证连续两次呈现不读回、只有显式 `render` 才递增读回；`launch.rs` 已切换到该呈现路径，launch JSON 输出 `full_readbacks=0`。其他地图需有对应安装内容再验。本仓库不含任何商业素材。