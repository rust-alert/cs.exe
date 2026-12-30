# CounterStrike CS7 第二轮架构验收报告（2026-12-30）

本轮按已批准 CS7 整改计划完成可执行部分并重新实测。证据目录：`E:\spark 花火引擎\.acceptance\cs7`（历史旧证据仍在 `cs-evidence`/`cs-capture`，不作为本轮数值）。Boost 生产代码提交到 `origin/dev`，产品固定到 `0e3d8a87e1282728463e55a8a8e6cc0d35695c72`。

## 已实测通过

| 门 | 结果 | 实测 |
|---|---|---|
| 正式产品依赖树脱离 Harness | 通过 | `cargo tree -p cs-game --no-default-features -e normal` 无 `sparkle-harness`；`cs-game` 的 `default=[]`，`dx12` 只启用 `sparkle-renderer/dx12` 与 `png`；Harness 仅在 `cs-acceptance` 验收驱动中使用 |
| CPU 构建与测试 | 通过 | `cargo check --workspace --no-default-features` 退出 0；`cargo test --workspace --no-default-features` 全绿 |
| BSP 模型/实体/天空/材质 | 通过（天空环境渲染除外，见未关闭） | `dmodel_t` 64 字节；模型区间/源面唯一归属校验；完整实体键值解析；`func_illusionary` `rendermode=5` 保留为 Additive（`renderamt/255`）；其他刷子实体不再误丢弃；sky 不再当工具面；`AssetReport`/`Scene::validate_strict` 扩展通过 |
| 真实地图复核 | 通过 | 三图 `inspect`/`validate` 退出 0 且 `strictly_valid=true`：Italy `source 8528 / accepted 8492 / excluded 36 / objects 88 / models 102 / sky 653 / additive 0`；Havana `13864 / 13852 / 12 / 168 / 242 / 1049 / 60`；747 `7625 / 7505 / 120 / 142 / 155 / 140 / 0` |
| 统一权威运行时/时钟 | 通过 | `SessionDescriptor`（内容/场景身份、出生位姿、60 Hz、最大 8 步/帧、viewport、初始输入）驱动 report/capture/launch/acceptance；report 三个入口同摘要，`fixed_consistent=true`、`display_600_consistent=true`；暂停、失焦释放抓取/指针、R 回出生朝向、虚拟 light step 与 f32 位模式 v2 digest 已落地 |
| GPU 驻留与增量更新 | 通过 | 产品 `cs7_gpu_rework` 两个真实 DX12 用例通过：加法在 opaque 后绘制、半透明解析值准确、同深度贴花可叠加且不写深度；同一场景仅改 lightmap 时 `geometry_uploads=1`、`material_updates=1`、`texture_uploads=1`、`lightmap_update_bytes=1024`，重复帧不再上传。真实 `cs_747 launch --frames 30`：`steps=30`、`rendered_frames=6`、`full_readbacks=0`、`geometry_uploads=142`（仅初始驻留）、`material_updates=57`、`texture_uploads=57`、`lightmap_update_bytes=1032192`，增量更新沿交换链真实发生 |
| 产品验收套件 | 通过 | `cargo test --workspace --features cs-acceptance/dx12` 全绿：cs-acceptance `geometry_g 4`、`gpu_scene 12`、`lifecycle 6`、新增 `cs7_gpu_rework 2`，cs-assets 11、cs-runtime 6 等；证据在 `cs7\harness` |
| 真实窗口与脚本 | 通过（系统事件注入未自动化） | `counterstrike launch cs_italy --frames 5`：窗口创建、DXGI swapchain、`steps=5`、`rendered_frames=1`、`presented_frames=2`、`full_readbacks=0`；`cs_747 --frames 30` 同样退出 0；`scripts/launch.mjs` 与 `scripts/counterstrike.mjs` 增加 `--features dx12` 且 `node --check` 通过；`WM_SIZE` 重建交换链与目标、`WM_KILLFOCUS` 释放按键/抓取/指针、最小化停止提交并在恢复后重绘已接入 `launch.rs` |

## 关键证据文件（`E:\spark 花火引擎\.acceptance\cs7`）

- 三图 `*.inspect.json`、`*-validate.json`、`*-report.json`、`*-spawn.png`、`*-60.png`、`*-capture*.json`；三图 1280×720 捕获均通过，`cs_italy-spawn.png` 可见恢复后的蓝色天空，`cs_havana-spawn.png` 保留建筑与加法光效。
- `italy-launch.json`、`747-launch.json` 为真实 DX12 窗口启动记录，含 `resident_stats` 与统一会话快照。
- `harness\gpu\CS-Hxx\*`、`harness\lifecycle\CS-Hxx\*` 由标准 Harness 驱动写出。

## 未关闭 / 已知边界（不宣称完全通过）

1. **六方向天空 cubemap 尚未实现**：当前 sky 面作为独立 `MaterialKind::Sky` 几何保留并绘制纯色天空，已解决 Italy 天空被清屏为黑色的问题，但没有六方向纹理、相机旋转的 cubemap 采样以及独立 sky pass；D01–D08 中“六向有色天空旋转/仅平移无视差/缺一方向诊断”缺少对应实现与夹具。
2. **普通刷子实体高级混合模式**：`rendermode` 2/4 等目前按贴图 Opaque/Masked 合批显示，未分别实现纹理模式/固体模式独立材质状态；Havana 10 个 `func_illusionary` 模式 5 已独立保留。
3. **独立桌面生命周期事件注入未做自动化**：`WM_SIZE`/`WM_KILLFOCUS`/最小化路径已接入宿主循环，但本轮只实测了正常窗口启动、帧推进、交换链呈现及零整帧读回；没有向真实窗口发送尺寸/焦点/最小化消息的自动证据。
4. **独立安装包与发布目录**：本轮未新增独立安装器/发布压缩包；正式二进制仍是 `cargo build -p cs-game --features dx12` 产物（仓库不含商业素材）。
5. **外部兼容项目源码对照**：Xash3D FWGS、ReHLDS、HLSDK Portable、TrenchBroom 本轮未拉取运行，详见 `COMPATIBILITY_MATRIX.md`，不写成通过。
6. **P01–P10 产品反例夹具**：现有测试覆盖空几何、缺纹理、H01–H18、CS7 加法/增量驻留与运行时确定性；未为 P01–P10 逐条建立独立产品证据文件。