# CounterStrike CS7 第二轮架构验收报告（2026-12-30）

本轮按已批准 CS7 整改计划完成可执行部分并在第二位提交上重新实测。当前 Boost `dev` 提交 `cb62a0cf410a73f42063e96ded70fb39a3d497c1`（在 `14bf70368` 六向天空图集之上修复 DX12 交换链原地 `ResizeBuffers`，避免 `WM_SIZE` 时重复创建同一 HWND 交换链失败），产品固定到同一完整 SHA。最新天空/交付证据目录：`E:\spark 花火引擎\.acceptance\cs7-sky`；首轮证据仍在 `E:\spark 花火引擎\.acceptance\cs7`（未覆盖），旧 `cs-evidence`/`cs-capture` 不作为本轮数值。

## 已实测通过

| 门 | 结果 | 实测 |
|---|---|---|
| 正式产品依赖树脱离 Harness | 通过 | `cargo tree -p cs-game --no-default-features -e normal` 无 `sparkle-harness`；`cs-game` 的 `default=[]`，`dx12` 只启用 `sparkle-renderer/dx12` 与 `png`；Harness 仅在 `cs-acceptance` 验收驱动中使用 |
| CPU 构建与测试 | 通过 | `cargo check --workspace --no-default-features` 退出 0；`cargo test --workspace --no-default-features` 全绿 |
| BSP 模型/实体/天空/材质 | 通过 | `dmodel_t` 64 字节；模型区间/源面唯一归属校验；完整实体键值解析；`func_illusionary` `rendermode=5` 保留为 Additive（`renderamt/255`），普通实体 `rendermode=2/4` 保留为独立 Alpha（`renderamt/255`）；其他刷子实体误丢弃已修；worldspawn `skyname` 提取并核对六方向 TGA 存在性（与天空图集共用 `missing_sky_directions`）；`AssetReport`/`Scene::validate_strict` 扩展通过 |
| 真实地图复核 | 通过 | 三图 `inspect`/`validate` 退出 0 且 `strictly_valid=true`：Italy `source 8528 / accepted 8492 / excluded 36 / objects 164 / models 102 / sky 653 / additive 0 / skyname=green / sky dirs=6`；Havana `13864 / 13852 / 12 / 540 / 242 / 1049 / 60 / hav / 6`；747 `7625 / 7505 / 120 / 155 / 155 / 140 / 0 / backalley / 6`。mode2/4 独立状态使对象数较首轮增加，计入实际材质桶 |
| 统一权威运行时/时钟 | 通过 | `SessionDescriptor`（内容/场景身份、出生位姿、60 Hz、最大 8 步/帧、viewport、初始输入）驱动 report/capture/launch/acceptance；report 三个入口同摘要，`fixed_consistent=true`、`display_600_consistent=true`；暂停、失焦释放抓取/指针、R 回出生朝向、虚拟 light step 与 f32 位模式 v2 digest 已落地 |
| GPU 驻留与增量更新 | 通过 | `cs7_gpu_rework` 四个真实 DX12 用例通过：加法在 opaque 后绘制、半透明解析值准确、同深度贴花可叠加且不写深度；同一场景仅改 lightmap 时 `geometry_uploads=1`、`material_updates=1`、`texture_uploads=1`、`lightmap_update_bytes=1024`，重复帧不再上传；六方向颜色用例验证 +Z 蓝、绕 Y 旋转后中心转 +X 红、仅平移颜色不变、天空区域 object_id=0 且 depth=1；六面图集用例验证方向 tile 采样与非法 6:1 图集拒绝。真实 `cs_747 launch --frames 30` 重新生成记录含 `full_readbacks=0` 与驻留计数 |
| 六方向天空环境 pass | 通过 | Boost `SceneSky`/`sky.hlsl` 反投影全屏三角支持六面水平图集（+X,-X,+Y,-Y,+Z,-Z）与颜色回退；产品 `present.rs` 跳过天空面几何、启用环境 pass；资产层解码三个 `skyname` 的六向 256×256 TGA 组成 1536×256 RGBA8 图集并计算平均色回退；新增 `cs7_six_face_sky_atlas_samples_direction_tiles_and_rejects_bad_shape` 验证 +Z 面为洋红、绕 Y 旋转后 +X 面为红、非 6:1 图集被拒绝；`cs_italy-60.png` 天空区域已是真实天空贴图（不再清屏为黑） |
| 产品验收套件 | 通过 | `cargo test --workspace --features cs-acceptance/dx12` 全绿（含 cs7_gpu_rework 4、gpu_scene 12、p_contracts 10、cs-assets 13 等）；修正无 `CS_EVIDENCE_DIR` 时不再强制断言 PNG；`cs-game --features dx12` 覆盖真实 Win32 `SendMessageW`（`WM_SIZE` 800x450、最小化 0x0 不覆盖尺寸、恢复 640x360、`WM_KILLFOCUS`/`WM_SETFOCUS`）；新增 `cs-acceptance::evidence` 规则库与 `p_contracts` 10 个正反例（退出码不一致/失败报 0、零断言、未执行场景、Headless 开窗、worker 超时未回收、证据缺失/空文件、全清屏、缺材质靠非黑像素放行、相机与画面步号不符报精确 `camera_step`/step、缺 diff 报告），通过时写出 `p-contracts/Pxx/report.json` |
| 六向缺面回退反例 | 通过（加载、诊断、进程截图） | 单元层：`sky_atlas_requires_all_six_directions_and_reports_missing_name` 放 5 面 TGA 精确报 `testdn.tga`，不生成局部图集/平均色。端到端：`scripts/verify-missing-sky.mjs` 在临时安装用 junction 接入真实 `valve`、`maps`、WAD 与 `gfx/env` 其余文件，仅漏 `greendn.tga`，调用最新发布二进制：`inspect --lenient` 退出 0 且 `missing_resources=1`、`sky_texture_directions_present=5`、issue 精确含 `greendn.tga`；`validate` 与严格 `capture` 均退出 1（`missing=1`）；`capture --lenient` 退出 0，报告同样记 `missing_resources=1`/方向 5，并生成 `cs_italy-fallback.png`，截图天空区域为默认蓝灰回退色、墙地模型正常绘制 |
| 独立发布目录与 MSI 安装器 | 通过（目录 + ZIP + MSI） | `scripts/package.mjs` 生成 `dist/counterstrike-win-x64/`（二进制、清单、校验和、README）与 ZIP；二进制 SHA256=`8a6bea05076a47f0074a751d34bd7b8b657352611ca491a950fd84e9684d61cb`，ZIP SHA256=`05038b0f95c2ceab0051968e20d11845ad0c022182aa125506d04dae7e810a56`；`verify-install.mjs` 解压 ZIP 后以仅 `C:\Windows\System32;C:\Windows` 的 PATH 完成校验和、doctor、capture、错误命令退出 2、缺失安装退出 1、help 与两轮 launch，全部通过。`scripts/package-msi.ps1` 用 WiX 4.0.6 从 `scripts/installer.wxs` 生成 `dist/counterstrike-win-x64.msi`（450,560 字节，SHA256=`7546678b409e46c010c336c2338ee9995bab4abd0bda1fecf16bb596120d688f`，36 位 Program Files 安装目录 `CounterStrike`）；`scripts/verify-msi.ps1` 实测 `msiexec /i /qn` 退出 0、安装文件集与 manifest SHA 一致、已安装 exe `doctor` 与 `capture --map cs_italy` 退出 0 且产出 PNG、`msiexec /x /qn` 退出 0 且 exe 移除，报告 `verify-msi.json` |
| 产品 CLI 反例与外部对照 | 部分通过 | `cli_contracts.rs` 5 项全绿（未知命令 2、缺失安装 1、截断 BSP 拒绝、缺失安装 capture 非零、help）；无 GPU 错误文案统一；四外部参考仅静态文件读取（矩阵有记录） |
| 外部窗口生命周期（进程级） | 通过（两轮实例，含帧计数与逐像素差分） | `scripts/verify-window-lifecycle.ps1` 按 `CounterStrikeWindow` 类找真实产品窗口，外部客户区 960×540→884×521、`WM_KILLFOCUS`/`WM_SETFOCUS`、最小化确认 `IsIconic=true` 且存活、恢复、`WM_CLOSE` 退出 0；`launch --out` 两轮均 `quit_reason=closed`、最终尺寸与客户区一致、`resize_rebuilds=1`、`minimized_poll_ticks>0`、`minimized_presented_frames=0`、`presented_after_resume=1`、`presented_frames=3`、`full_readbacks=0`。新增真实屏幕客户区截图：按线程临时切换 Per-Monitor DPI 感知后 `ClientToScreen`+`CopyFromScreen`，在最小化前与恢复后各抓一张物理像素 BMP（本机 150% 缩放，1326×781），两轮前后 BMP SHA256 分别相同、采样 147 色/平均亮度约 96.8（非黑非空），证明恢复后客户区画面与最小化前逐像素一致；报告 `verify-window.json` 含 BMP 路径、哈希和采样统计 |
| H01–H12 命名矩阵 | 通过（12/12） | `scripts/verify-h-matrix.mjs`（`pnpm run verify:h-matrix`）实际重新运行独立安装、缺面天空、窗口生命周期、MSI 验证四个子进程并全部退出 0，按名称生成 H01 独立目录启动、H02 脱离 PATH/Cargo、H03 独立 capture、H04 CLI 反例、H05 缺失资源诊断、H06 窗口创建与 resize、H07 焦点保持、H08 最小化零呈现、H09 恢复后继续呈现且尺寸一致、H10 关闭退出与多轮隔离、H11 MSI 安装运行卸载、H12 恢复前后客户区逐像素一致，逐项绑定子报告路径；报告 `E:\spark 花火引擎\.acceptance\cs7-h-matrix\verify-h-matrix.json` |

## 关键证据文件

- `E:\spark 花火引擎\.acceptance\cs7-sky\`：三图 `*-inspect.json`、`*-validate.json`、`*-capture-spawn.json`、`*-capture-60.json`、`*-spawn.png`、`*-60.png`、`*-launch.json`（当前 SHA 重新生成）。
- `E:\spark 花火引擎\.acceptance\cs7-sky\cs_italy-60.png`：天空区域显示 `green` 六向 TGA 图集中的真实云层贴图（非程序化纯色）；Havana/747 重新捕获通过。
- `E:\spark 花火引擎\.acceptance\cs7-install-verify\verify-report.json`：最新 ZIP 解压后脱离源码/PATH/Cargo 的自动化报告（含 `italy.png`）。
- `E:\spark 花火引擎\.acceptance\cs7-missing-sky\verify-missing-sky.json` 与 `cs_italy-fallback.png`：仅缺 `greendn.tga` 的真实 `cs_italy` 进程级 strict 拒绝 / lenient 回退截图证据。
- `E:\spark 花火引擎\.acceptance\cs7-window-lifecycle\verify-window.json`：两轮真实进程外部窗口 resize/失焦/最小化/恢复/关闭验证报告，含 `round-{1,2}-before-minimize.bmp` / `round-{1,2}-after-restore.bmp` 逐像素一致的哈希与采样统计（同目录附人工可读 PNG）。
- `E:\spark 花火引擎\.acceptance\cs7-msi-verify\verify-msi.json`：MSI 静默安装、已安装 exe doctor/capture、静默卸载报告（含 `install.log`/`uninstall.log`/`italy.png`）。
- `E:\spark 花火引擎\.acceptance\cs7-h-matrix\verify-h-matrix.json`：H01–H12 命名矩阵报告，含四个子脚本退出码与每项证据路径。
- `E:\spark 花火引擎\.acceptance\_tools\wix4\`：WiX 4.0.6 MSI 构建工具（项目外验收缓存）；WiX 7 要求接受 OSMF 协议，未采用。
- 运行 `CS_EVIDENCE_DIR=E:\spark 花火引擎\.acceptance\cs7-sky\evidence-current cargo test -p cs-acceptance --test p_contracts --test gpu_scene --test lifecycle` 生成当前 `p-contracts/`、`gpu/`、`lifecycle/` 证据。
- `E:\spark 花火引擎\.acceptance\cs7\harness\`：首轮标准 Harness 证据（历史保留，不作为当前修订证明）。
- `E:\vmz 全栈开发\.acceptance\_tmp\cs7-install-test\`：独立发布目录脱离源码/PATH/Cargo 的冒烟输出。

## 未关闭 / 已知边界（不宣称完全通过）

1. **外部兼容项目运行对照**：四项目已完成浅克隆、提交固定与关键文件静态读取（矩阵有记录），但未在本机运行 Xash3D/ReHLDS/TrenchBroom 或与 HLSDK Portable 做动态画面差分，不写成动态通过。
2. **P01–P10 产品反例夹具**：`cs-acceptance::evidence` 规则与 `p_contracts` 10 项正反例测试已通过并写 `report.json`；尚未把每条规则接到对应真实产品进程（如 GUI 进程窗口枚举、worker 子进程超时、真实相机步号回读）的端到端证据链。
3. **无 GPU 环境实测**：MSI 安装器与窗口生命周期（含恢复前后逐像素一致）已闭环并实测；无 GPU 诊断错误文案已接入，但仍未在真实禁用 GPU 的环境中完成进程级退出码实测，不写成通过。外部兼容动态对照与 P01–P10 真实进程证据链仍未闭合（同第 1、2 项）。