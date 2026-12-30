# CounterStrike CS7 第三轮独立复验与残余缺口收口报告（2026-12-30）

本轮针对第二轮验收报告执行独立复验，并补齐 E1–E5 残余缺口。**不采信任何仓库自报的 `passed=true` 作为结论**：以下每项均来自本轮独立重跑、独立脚本重算或反例；证据统一位于 `E:\spark 花火引擎\.acceptance\cs8\`（旧 `.acceptance\cs7*` 保留未覆盖）。

## 0. 冻结基线与本轮产物身份

- **代码基线**：`CounterStrike` 仓库提交 `1cf80b163ffa4a547aec055cbeb230c1a86a3c3b`（与 `origin/dev` 一致，本轮改动前工作树干净）。
- **Boost 修订**：全部 sparkle 依赖固定为 `cb62a0cf410a73f42063e96ded70fb39a3d497c1`（`Cargo.toml` 以 `rev` 锁定，本地 `boost.rs` dev 分支前进不影响本仓）。
- **锁文件**：`Cargo.lock` 起始 SHA256 `611f48157f1a54abfc3a23dde9d3eba686345346d48ee680bd4661bdea52380a`，本轮仅新增 `cs-game` 一行依赖（`git diff --numstat` = `1 0 Cargo.lock`），所有 Boost 包 checksum 未变，当前 SHA256 `8157e19bf13fb01495471ac6574c56875dd497574b1e166f9be3aeb3b303057d`。
- **起始基线上游 CI**：GitHub Actions run `52693486088`（提交 `1cf80b16`）状态 `success`、此前 run `52690785615`（`994e6e8`）`success`。
- **本轮交付物身份**（新增 `build.rs` + `identity.rs`，在 report / capture / launch JSON 顶层写入 `build{product_sha, boost_rev, binary_sha256, binary}`）：
  - release 二进制 `dist/counterstrike-win-x64/counterstrike.exe`：SHA256 `8d6b5336720716e00e3d475754edbf852b1c58201e395a4edca83b627449527b`，1,131,008 字节。
  - 独立 ZIP `dist/counterstrike-win-x64.zip`：SHA256 `984e052e92a62e7781442340fed5b9763f2de6a603e7e75ba51523ad8033a95c`。
  - MSI `dist/counterstrike-win-x64.msi`：450,560 字节，SHA256 `285692e125348b803892325704b87fd7220f6a6e0b0b5206addbe9848f3e3185`。

## 1. 本轮代码改动（E1–E5）

1. **E1 原始精度捕获与构建身份**：`present.rs::write_capture` 新增写出紧致小端 `<stem>.object-id.u32` 与 `<stem>.depth.f32`（1280×720 各 3,686,400 字节），JSON 记录 `object_id_raw/depth_raw/pixels`；新增反例单测 `raw_capture_preserves_object_ids_beyond_255_and_full_depth_precision`。原 8-bit 缩放 PNG 仅保留作预览。
2. **E2 真实地图矩阵**：新增 `projects/acceptance/cs-acceptance/tests/g2_real_map_matrix.rs`（3 图 × 6 视角 + 连续光照序列，落盘 raw 文件与 `matrix.json`）。矩阵在 `cs_747` 暴露出**真实产品缺陷**：`update_lightmaps` 用 `scene.objects` 下标直接索引 `scene3d.materials`，而呈现层构建时跳过天空面导致两者错位，动态 lightmap 被写到错误材质、画面上完全无变化。已改为按 `instance.object_id → instance.material → material.id` 定位驻留材质；修复后 747 连续光照序列出现可见变化（`distinct_frames=2`，view `animated-object-2`），launch 驻留统计随之改变（`material_updates` 64→57、`texture_uploads` 65→58、`lightmap_update_bytes` 1,142,784→1,032,192）。
3. **E3 证据链边界**：`p_process_chain.rs` 的 P06 必交文件扩为 6 个（含 `headless.object-id.u32`、`headless.depth.f32`）；P05 报告显式写入 `"product_worker":false` 与边界说明；P08/P10 优先读取本轮 `CS_EVIDENCE_DIR` 下的 gate8 报告（找不到才回退 `cs7-*` 历史目录）。
4. **E4 文档**：本文件与 `COMPATIBILITY_MATRIX.md` 按本轮实际执行结果重写。
5. **E5 提交与 CI**：见第 3 节。

## 2. 八门硬门独立复验结果

| 门 | 结果 | 本轮独立证据与关键数字 | 已知边界 |
|---|---|---|---|
| G1 Boost 修订线 | 通过 | `gate1/tree-cs-game-dx12.txt` + `gate1-summary.json`：`cs-game --features dx12 -e normal` 共 54 条 boost crate 行，唯一 `rev=cb62a0cf410a73f42063e96ded70fb39a3d497c1`；本地 cargo 缓存源码路径 `boost.rs-206b35ed6de7ca58/cb62a0c` | 无 |
| G2 产品依赖树与 CPU 构建 | 通过 | `cargo tree -p cs-game --features dx12 -e normal` 不含 `sparkle-harness`（验收包树才含）；`gate1/cpu-check-cs-game.log` exit 0；`gate2/check-workspace-cpu.log`、`gate2/test-workspace-cpu.log` 全绿（`--workspace --no-default-features --locked`） | 无 |
| G3 BSP / 对象身份独立校验 | 通过 | 独立 Node 脚本 `independent-bsp-check.mjs` 直接解析 BSP30 原始 lump（不调用 `cs-assets`）：`independent-bsp-check.json` 与产品 `product/*-inspect.json` 一致——Italy models 102 / faces 8528 / sky 653 / aaatrigger 36 / max_entity_model 101 / skyname `green` / func_illusionary 20；Havana 242 / 13864 / 1049 / 12 / 241 / `hav` / func_illusionary 102（其中 rendermode5+renderamt150 = 10，对应 additive_faces=60）；747 155 / 7625 / 140 / 120 / 154 / `backalley` / func_illusionary 64（rendermode5=0，故 additive_faces=0）。三图模型区间均全覆盖、无重叠、无越界，model 记录步长 64 字节余数 0（48 字节有非零余数）。`binary_sha256` 与 dist 实际文件哈希一致 | 无 |
| G4 画面语义（真实捕获原始精度） | 通过 | 最终二进制重采三图 spawn/60 共 6 帧，独立 Node 脚本 `independent-capture-analysis.mjs` 解码 PNG+raw 重算（`product/*.analysis.json`）：Italy spawn 天空(id==0) 138,137 px、清屏色(4,5,8)±1 计数 0、天空平均 RGB [146.54,148.72,215.93]；Italy-60 天空 88,591 px、clear_like 0、mean [186.46,176.72,254.36]。Havana spawn 加法对象 id=175 覆盖 268,778 px（29.16%），区域内 106,018 种不同 RGB、亮度均值 164.46/σ59.62、纯白仅 2.7%、底层深度有 343 个 5 位有效值且不写深度（`havana-additive-region-check.mjs`）→ 为加法混合覆盖而非纯色遮挡板。原始 u32：Havana spawn max_id=534，有 4 个 id>255 的真实对象（8-bit 预览不可表达）；raw f32 深度：Italy spawn 在 (0.9764,1) 内 66,059 个不同 9 位精度值，Italy-60 268,814 个，747-60 105,538 个，NaN/Inf=0。G2 矩阵另断言：同渲染器仅相机变化 `geometry_uploads/texture_uploads` 不增长；v6 返回出生视角与 v1 的颜色/ID/深度 SHA 完全一致（18 帧条目，`g2/matrix.json`） | `cs-runtime` 为自由移动无碰撞：v4/v5 的受控位移在 Havana/747 会穿出实体（画面对应 id==0 天空或单对象）；60 步固定输入脚本 Havana 终点 921,600 px 全为 id=175（旧轮同值，非回归）；有效几何覆盖以 v1–v3 与 spawn/60 捕获为准 |
| G5 权威会话 | 通过 | 独立脚本 `gate5-session-check.mjs` → `gate5-session-check.json` passed=true：三图 report 与 capture(spawn)、capture(60) 的 `SessionDescriptor` 逐字段相等；`spawn_yaw` Italy 3.124139 / Havana 3.141593 / 747 1.570796；`fixed_hz=60`、`max_steps_per_frame=8`；report `fixed_steps=600`、`fixed_consistent=true`、`display_600_consistent=true`，固定步重复与 30/60/144Hz 显示刷新末态 digest 全部相同；capture60 `camera_step=frame_step=step=60`；launch `steps=ticks=30`、`full_readbacks=0`、`quit_reason=frame-limit` | 只核对 600 步**末态** digest（固定步与 30/60/144Hz 三档），未导出逐 step 摘要序列 |
| G6 GPU 驻留与增量更新 | 通过 | 新真实 DX12 测试 `g6_gpu_residency.rs` → `g6/g6-gpu-residency.json`：静止 300 帧与仅相机旋转 300 帧 `geometry_uploads=1, texture_uploads=0, material_updates=0`；仅 lightmap 改变 `geometry_uploads=1, material_updates=1, texture_uploads=1, lightmap_update_bytes=64`，重复同帧不再更新；三轮新建设备加载/卸载每轮 `geometry_uploads=1, resident_geometry_bytes=200`；双设备代际交替渲染各自保持 `geometry_uploads=1`。另有 `cs7_gpu_rework` 4 项 + `gpu_scene` 12 项通过；747 真实 launch 30 tick 记录 `full_readbacks=0, device_rebuilds=0, geometry_uploads=154, material_updates=57, texture_uploads=58` | 驻留计数为真实 DX12 设备经 sparkle 渲染器返回；场景/纹理数据为合成夹具（G4 真实地图矩阵补足真实内容侧上传不增长断言） |
| G7 无头 / 失败路径 | 通过（含一项明确边界） | `CS_EVIDENCE_DIR=cs8/gate7 cargo test -p cs-acceptance --test p_process_chain` exit 0，产出 P01–P10 共 11 份报告：P04 真实 headless capture 全程轮询 32,173 次未见可见 `CounterStrikeWindow`；P06 六文件齐全；P08 正例 missing=0 / 反例读取本轮 `gate8/missing-sky` 的 `cs_italy-fallback.capture.json`（missing=1 且 visible=920,207）仍按 P08 拒绝；P10 读取本轮 `gate8/window-lifecycle/verify-window.json`（3 断言、step=3）；P01 真 `validate cs_italy` 与失败进程退出码一致 | **P05 边界**：产品当前无独立 worker 子进程，P05 只验证测试派生通用子进程 200ms 超时 kill+wait 回收（`product_worker=false`），**不计为产品 worker 回收通过**；该口径在报告与规则字段中显式标注，属未关闭能力缺口而非已通过项 |
| G8 独立交付 | 通过 | 本轮新二进制重新打包并全部以 `cs8/gate8/` 为新输出执行：`verify-install.mjs` passed=true（exe SHA=`8d6b5336…`，ZIP=`984e052e…`，仅 `C:\Windows\System32;C:\Windows` PATH，doctor/capture/未知命令 2/缺失安装非零/help/两轮 launch 全过）；`verify-missing-sky.mjs` 10 项检查全 true（缺 `greendn.tga` 精确诊断、strict 拒绝、lenient 回退 920,207 可见像素）；`verify-window-lifecycle.ps1` 两轮均 passed、`resize_rebuilds=1`、最小化零呈现、恢复后呈现、前后 BMP SHA 相同逐像素一致、退出码 0；`verify-msi.ps1` 安装/运行/卸载全过且 MSI SHA=`285692e1…`；`gate8-aggregate.mjs` 按 `verify-h-matrix.mjs` 同一判定谓词读本轮四份子报告，H01–H12 12/12 true（`gate8/verify-h-matrix.json`） | 原 `scripts/verify-h-matrix.mjs` 硬编码 `cs7-*` 旧目录且会重跑覆盖旧证据，本轮未直接执行该脚本，改由独立汇总脚本读取本轮子报告；旧证据保留 |

## 3. 测试套件、提交与 CI

- `cargo test --workspace --features cs-acceptance/dx12 --locked` 全工作区 DX12 套件 exit 0（日志 `cs8/dx12-workspace-test.log`）：含 `g2_real_map_matrix`、`g6_gpu_residency`、`cs7_gpu_rework` 4、`gpu_scene` 12、`p_contracts` 10、`p_process_chain` 1、`cs-game` lib 7（含 identity 2 项与 raw 反例）、`history/lifecycle/geometry` 等全部通过。
- 提交与推送：本轮全部代码与报告提交为 `5650cf880642c440aaaf87e6ad1dabf5ea4e985e` 并推送 `origin/dev`；GitHub Actions run `52747396072`（`ci`，dev push，该提交）状态 `success`（job `check` completed/success）。
- 本文件的 CI 记录补写为随后一次纯文档提交，不改变代码与二进制身份；其 CI 结果以仓库 Actions 历史为准（同一条 `ci` 工作流，命令未变）。

## 4. 证据索引（`E:\spark 花火引擎\.acceptance\cs8\`）

- `gate1/`：`tree-cs-game-dx12.txt`、`tree-cs-acceptance-dx12.txt`、`cpu-check-cs-game.log`、`gate1-summary.json`。
- `gate2/`：`check-workspace-cpu.log`、`test-workspace-cpu.log`。
- `independent-bsp-check.mjs` / `independent-bsp-check.json`：G3 独立 BSP 解析。
- `g2/matrix.json`、`g2/*.png|*.u32|*.f32`（3 图×6 视角 + 747 光照 6 帧）、`g2-run.log`：G2 矩阵。
- `product/`：最终二进制三图 `*-inspect.json`、`*-validate.json`、`*-report.json`、`*-spawn/-60.capture.json`、raw u32/f32、`*.analysis.json`、`cs_havana-spawn.additive-region.json`、`*-launch.json`；`independent-capture-analysis.mjs`、`havana-additive-region-check.mjs`。
- `gate5-session-check.mjs` / `gate5-session-check.json`：G5 会话一致性。
- `g6/g6-gpu-residency.json`、`g6-run.log`、`dx12-workspace-test.log`：G6 与全工作区套件。
- `gate7/p-process-chain/P01..P10(+P08_NEGATIVE)/report.json`、`gate7-run.log`：G7。
- `gate8/install-verify/verify-report.json`、`gate8/missing-sky/verify-missing-sky.json` + `cs_italy-fallback.capture.json`、`gate8/window-lifecycle/verify-window.json` + BMP、`gate8/msi-verify/verify-msi.json`、`gate8/verify-h-matrix.json`、`gate8-aggregate.mjs`：G8。
- `release-build.log`：最终 release 构建日志。

## 5. 未关闭 / 已知边界（不宣称完全通过）

1. **产品 worker 回收（G7/P05）**：产品无独立 worker 子进程，P05 仅覆盖通用子进程超时回收并已在证据中标注 `product_worker=false`；如验收口径要求真实产品 worker 超时回收，此项仍为缺口。
2. **会话摘要粒度（G5）**：仅比较 600 步末态 digest（固定步与 30/60/144Hz），未逐 step 导出摘要序列。
3. **自由移动无碰撞（G2/G4）**：`cs-runtime` 预设输入路径不做碰撞/穿墙解算，受控大位移视角可能穿出实体；不属渲染正确性失败，但 60 步脚本不能作为行走碰撞证据。
4. **外部动态参考未在本轮重跑**：上一轮 Valve 官方运行时截图与 Xash3D/ReHLDS/HLSDK Portable/TrenchBroom 对照仅作历史记录，不绑定当前 HEAD，详见 `COMPATIBILITY_MATRIX.md`。
5. **CI 依赖环境**：`build.rs` 在无 `.git` 环境回退 `CS_BUILD_SHA=unknown`；identity 单测在 GitHub Actions checkout（含 `.git`）应可取得真实 SHA，如 CI 异常需单独复核（以第 3 节推送后 CI 状态为准）。
