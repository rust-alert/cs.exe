# CounterStrike × 外部格式/运行时兼容性矩阵（第三轮复验版，2026-12-30）

本矩阵只记录**实际执行到的依据**。语义：`动态实跑` 列只认本轮（HEAD `1cf80b16` + 二进制 `8d6b5336…`）真实执行并有证据文件的结果；上轮结果标注为历史不绑定当前 HEAD；未运行的格留空/写"未实跑"，不写成通过。未抄入任何 GPL 项目源码。证据根目录：`E:\spark 花火引擎\.acceptance\cs8\`。

| 对象 | 本轮用途 | 静态/文档对照范围 | 动态实跑（本轮执行结果） | 结论 / 边界 |
|---|---|---|---|---|
| Valve Half-Life SDK（`common/const.h`、`common/bspfile.h`、客户端实体渲染公开语义） | GoldSrc BSP 结构、`dmodel_t`、`TEX_SPECIAL`、`rendermode`、`RenderMod`、sky/触发材质语义 | 按公开结构定义独立重写；本轮用**不依赖 cs-assets 的独立 Node 脚本** `independent-bsp-check.mjs` 直接解析 BSP30（header/15 lump/face stride 20/texinfo stride 40/model stride 64/实体键值）并与产品 `inspect` 逐项比对 | 有：`independent-bsp-check.json` 对 `cs_italy`/`cs_havana`/`cs_747` 实跑 0.14s，模型区间全覆盖无重叠，sky/aaatrigger 面数、skyname、max_entity_model、func_illusionary 与产品一致（详见 ACCEPTANCE G3） | `dmodel_t` 64 字节、`rendermode=5` 加法、`TEX_SPECIAL` 仅 sky/触发类；三图结构与产品解析经独立 oracle 一致 |
| Valve 官方 Half-Life / Counter-Strike 运行时（本机 Steam 安装） | 外部动态画面参考 | 上轮记录：`hl.exe` 1.1.1.1、SHA256 `be7c061a…`，`PrintWindow` 1280×720 截图 161 色/非黑 0.9922、并排图 `side-by-side-product-vs-official.jpg` | **本轮未实跑**（上轮报告 `cs7-external-dynamic/verify-external-reference.json` 仅作历史参考，不绑定当前 HEAD/SHA） | 历史动态参考有效但非本轮证据；不写作"本轮动态通过" |
| Xash3D FWGS | 天空 cubemap 投影与表面材质参考（只读源码） | 上轮浅克隆 `563c445f…`，读取 `ref_skybox.c` 六面方向/s,t 投影与 `gl_rsurf.c` 的 `SURF_DRAWSKY`/`kRenderTrans*` 分支 | **本轮未实跑**。上轮运行失败原因：FWGS continuous Win32 包中 amd64 缺 64 位 `cstrike/cl_dlls/client.dll`；i386 补齐 `steam_api.dll`/`SDL2.dll` 后加载本机第 25 周年 `cstrike/cl_dlls/client.dll` 在加载阶段发生 `0xC0000005` 访问冲突，未产出画面 | 仅静态源码参考；动态列留空，不作为 oracle |
| ReHLDS | 服务端运行时参考 | 上轮浅克隆 `8305936010…`；tree 检索无客户端天空/材质渲染文件 | 未实跑 | 仅确认服务端定位，不覆盖客户端渲染 |
| HLSDK Portable | `const.h` 渲染常量与客户端实体语义参考 | 上轮浅克隆 `1db250cfe3…`；确认 `common/const.h`、`cl_dll/entity.cpp`、`cl_dll/hl/hl_baseentity.cpp` 存在 | 未实跑 | 仅核到文件身份；未拷贝源码 |
| TrenchBroom | Half-Life FGD `skyname`/`rendermode` 字段语义参考 | 上轮浅克隆 `77c5b70941…`；读取 `HalfLife.fgd`（rendermode 0–5、renderamt 1..255、`func_illusionary` 使用 RenderFields）与 `GameConfig.cfg` 指向 `gfx/palette.lmp` | 未实跑编辑器 | 仅字段语义对照 |
| Boost `sparkle-renderer`（`cb62a0cf410a73f42063e96ded70fb39a3d497c1`） | 正式三维场景渲染、DX12 驻留、捕获 PNG 与原始 u32/f32、天空图集 pass、同 HWND resize | 本轮 `cargo tree` 确认产品树全部 boost crate 锁定同一 rev、无 harness | 有：真实地图矩阵 `g2/matrix.json`（3 图×6 视角，仅相机变化上传不增长、v6==v1、747 动态 lightmap 可见变化）；`g6/g6-gpu-residency.json`（静止/旋转 300 帧、仅 lightmap 变更、三轮加载卸载、双设备代际）；真实三图 `capture`/`launch` 证据在 `product/`；窗口 resize 生命周期在 `gate8/window-lifecycle/` | 通过；本轮修复了呈现层动态 lightmap 按对象身份定位材质的真实缺陷 |
| Boost `sparkle-harness` | 仅验收测试驱动与只读观察 | `cargo tree -p cs-game` 不含；`cs-acceptance --features dx12` 使用 | 有：`cs7_gpu_rework` 4、`gpu_scene` 12、`g2_real_map_matrix`、`g6_gpu_residency` 真实 DX12 运行通过；产品 launch `full_readbacks=0` | 通过；不在产品依赖闭包 |
| CounterStrike 产品运行时 `cs-runtime` | 唯一权威会话、60Hz 固定步、暂停/失焦/退出/重开 | 本轮 `gate5-session-check.mjs` 只读产品工件独立核对 | 有：`gate5-session-check.json` passed=true，三图 report/capture(spawn)/capture(60) `SessionDescriptor` 逐字段相等，30/60/144Hz 与固定步 600 步末态 digest 相同；`gate7` P 链 11 份报告通过（P05 为通用子进程边界） | 通过；边界：仅比对 600 步末态 digest，未逐 step；无碰撞解算 |

## 材质状态记录（本轮 G4 实测补充）

| 来源 | 判定 | 场景/渲染表现 | 本轮独立实测 |
|---|---|---|---|
| worldspawn 普通贴图 | `Opaque`/`Masked` 按 WAD 纹理 alpha | 普通 alpha 或 0.5 cutoff | Italy/Havana/747 spawn/60 原始 u32 对象 ID 与 f32 深度已落盘；Havana spawn max_id=534（4 个 id>255），证明需 raw u32 保留身份 |
| `func_illusionary` + `rendermode=5` | `Additive`，alpha=`renderamt/255` | 不写深度、在 opaque 后绘制并混合 | Havana spawn 加法 id=175 区域 268,778 px 内 106,018 种 RGB、亮度 σ59.62、底层深度 343 个不同值且不写深度 → 混合覆盖非纯色遮挡（旧轮曾为纯色板问题） |
| 其他刷子实体（mode2/4） | 独立 `Alpha`（`renderamt/255`） | 各自分桶 | Havana 对象数 540，inspect `strictly_valid=true`；G2 v1–v3 全几何覆盖 |
| `sky` 贴图面 / `worldspawn.skyname` | `MaterialKind::Sky` 仅分类；六向 TGA 组成水平图集由 `SceneSky` pass 采样 | 不写 object id/深度 | Italy spawn 天空 138,137 px，清屏色(4,5,8)±1 计数 0，平均 RGB [146.54,148.72,215.93]；Italy-60 88,591 px、clear_like 0；747 室内无天空像素（sky=0 且全屏几何） |
| `clip`/`aaatrigger`/`null`/`origin` | 工具面排除并记入 `AssetReport.issues` | 不进入场景 | 独立 BSP：aaatrigger Italy 36 / Havana 12 / 747 120，与产品 excluded_faces 36/12/120 完全一致 |
