# CounterStrike CS7 第二轮架构验收报告（2026-12-30）

本轮按已批准 CS7 整改计划完成可执行部分并在第二位提交上重新实测。当前 Boost `dev` 提交 `14bf703682a3d40ad59761d60643b0e80df81ae7`（在 `8677056f` 之上为 DX12 天空 pass 绑定六面纹理图集），产品固定到同一完整 SHA。最新天空/交付证据目录：`E:\spark 花火引擎\.acceptance\cs7-sky`；首轮证据仍在 `E:\spark 花火引擎\.acceptance\cs7`（未覆盖），旧 `cs-evidence`/`cs-capture` 不作为本轮数值。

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
| 六向缺面回退反例 | 通过（加载/诊断层） | 新增 `sky_atlas_requires_all_six_directions_and_reports_missing_name`：临时安装布局放 5 个方向 TGA，断言 `missing_sky_directions` 精确报 `testdn.tga`，`load_sky_atlas` 与 `load_sky_colors` 均返回 `None`（不伪造局部图集/平均色）；补第 6 面后得到 12×1 六面图集。`AssetReport.missing_resources` 同步记 `missing_sky_texture`，strict 拒绝 |
| 独立发布目录 | 通过（目录 + ZIP 形态） | `scripts/package.mjs` 从 release 二进制生成 `dist/counterstrike-win-x64/`（`counterstrike.exe`、`manifest.json`、`PACKAGE.json`、`SHA256SUMS.txt`、`README.txt`）与 `dist/counterstrike-win-x64.zip`；二进制 SHA256=`30b1a53effd13caf8e97b87cd4dd1bb289ad9c9915b08f522be721a606a9c3ba`（1,124,864 字节），ZIP SHA256=`f03ff8fc5daf9ca8476e7c4b478df0b4c677eac38689693b1beaf68d5c678e95`（含真实六向 TGA 图集采样）。新增 `scripts/verify-install.mjs` 自动化：解压 ZIP 到 `E:\spark 花火引擎\.acceptance\cs7-install-verify`，PATH 仅 `C:\Windows\System32;C:\Windows`，cwd 在解压目录；实测 `sha256_matches_manifest`、`doctor`、`capture --map cs_italy --out`、未知命令退出 2、缺失安装退出 1、`--help`、`cs_italy`/`cs_747` 两轮 `launch --frames 2` 全部通过，报告 `verify-report.json` |
| 产品 CLI 反例与外部对照 | 部分通过 | 新增 `projects/bindings/cs-game/tests/cli_contracts.rs` 5 项全绿：未知命令退出 2、缺失安装退出 1、自建截断 BSP 拒绝并报结构错误、缺失安装 capture 非零、help 正常；无 GPU 初始化错误已统一带“DX12 GPU 初始化失败（无可用 GPU、驱动过旧或硬件加速被禁用）”诊断。四外部参考已浅克隆并读取 Xash3D `ref_skybox.c`/`gl_rsurf.c`、TrenchBroom Half-Life FGD、HLSDK Portable/ReHLDS 文件树（见矩阵） |

## 关键证据文件

- `E:\spark 花火引擎\.acceptance\cs7-sky\`：三图 `*-inspect.json`、`*-validate.json`、`*-capture-spawn.json`、`*-capture-60.json`、`*-spawn.png`、`*-60.png`、`*-launch.json`（当前 SHA 重新生成）。
- `E:\spark 花火引擎\.acceptance\cs7-sky\cs_italy-60.png`：天空区域显示 `green` 六向 TGA 图集中的真实云层贴图（非程序化纯色）；Havana/747 重新捕获通过。
- `E:\spark 花火引擎\.acceptance\cs7-install-verify\verify-report.json`：最新 ZIP 解压后脱离源码/PATH/Cargo 的自动化报告（含 `italy.png`）。
- 运行 `CS_EVIDENCE_DIR=E:\spark 花火引擎\.acceptance\cs7-sky\evidence-current cargo test -p cs-acceptance --test p_contracts --test gpu_scene --test lifecycle` 生成当前 `p-contracts/`、`gpu/`、`lifecycle/` 证据。
- `E:\spark 花火引擎\.acceptance\cs7\harness\`：首轮标准 Harness 证据（历史保留，不作为当前修订证明）。
- `E:\vmz 全栈开发\.acceptance\_tmp\cs7-install-test\`：独立发布目录脱离源码/PATH/Cargo 的冒烟输出。

## 未关闭 / 已知边界（不宣称完全通过）

1. **天空缺方向渲染夹具**：加载/诊断层已覆盖缺一面 TGA 不生成局部图集与平均色、报精确缺失文件名、strict 拒绝；真实六向图集逐像素采样和旋转已通过；尚未在真实地图安装目录临时移除一张 `gfx/env/*.tga` 后跑 `capture` 进程的端到端截图回退证据。
2. **外部兼容项目运行对照**：四项目已完成浅克隆、提交固定与关键文件静态读取（矩阵有记录），但未在本机运行 Xash3D/ReHLDS/TrenchBroom 或与 HLSDK Portable 做动态画面差分，不写成动态通过。
3. **P01–P10 产品反例夹具**：`cs-acceptance::evidence` 规则与 `p_contracts` 10 项正反例测试已通过并写 `report.json`；尚未把每条规则接到对应真实产品进程（如 GUI 进程窗口枚举、worker 子进程超时、真实相机步号回读）的端到端证据链。
4. **窗口系统生命周期全流程**：真实 Win32 消息注入已覆盖 `WM_SIZE`/最小化恢复/焦点切换；未在真实裸机进程上自动驱动外部调整窗口尺寸、最小化和失焦后连续呈现帧数的完整 H01–H10 矩阵。
5. **安装器形态与 GPU 缺失实测**：当前提供独立目录与 ZIP 发布包及校验清单，不是 MSI/NSIS 安装程序；无 GPU 诊断错误文本已接入，但没有在禁用 GPU 的环境完成进程级退出码实测。