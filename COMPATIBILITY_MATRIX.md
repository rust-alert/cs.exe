# CounterStrike × 外部格式/运行时兼容性矩阵（CS7，2026-12-30）

本矩阵只记录本轮实际依据与本机核对到的范围。未在本机加载或对照的第三方项目不写成通过；未抄入任何 GPL 项目源码。

| 对象 | 本轮用途 | 实际对照范围 | 结论/边界 |
|---|---|---|---|
| Valve Half-Life SDK（`common/const.h`、`common/bspfile.h`、客户端实体渲染公开语义） | GoldSrc BSP 结构、`dmodel_t`、`TEX_SPECIAL`、`rendermode`、`RenderMod` 常量、sky/触发材质语义 | 按公开结构定义独立重写 Rust 解析；未拷贝 SDK 源码；本机真实 `cs_italy`/`cs_havana`/`cs_747` 内容交叉核对 | `dmodel_t` 64 字节；`rendermode=5` 为加法；`TEX_SPECIAL` 仅 sky 与触发/液体类工具；三图结构校验通过 |
| Xash3D FWGS | 行为参考（模型/实体/天空/透明消费思路） | 本轮未在本机拉取源码或运行，不以该项目作为验收 oracle | 未对照，仅保留为后续人工复核项 |
| ReHLDS | 行为参考 | 未拉取、未运行 | 未对照 |
| HLSDK Portable | 行为参考 | 未拉取、未运行 | 未对照 |
| TrenchBroom | 行为参考（实体/天空间编辑语义） | 未拉取、未运行 | 未对照 |
| Boost `sparkle-renderer`（`dev` `8677056f8b3f3429a4a62f54450fcfb75b7e1fb7`） | 正式三维场景渲染、DX12 驻留、生成捕获 PNG、六方向天空 pass | 本机 DX12 测试与真实地图启动/捕获；产品固定到该修订 | 通过；`cs-game` 正式依赖树不再含 `sparkle-harness` |
| Boost `sparkle-harness` | 仅作为验收测试驱动和只读观察（`Dx12Scene3dRenderer::render` 显式读回用于逐像素断言） | `cs-acceptance` 的 `dx12` 特性使用；不在 `cs-game` 正式依赖闭包 | 通过；launch 走 `present_scene`，`full_readbacks=0` |
| CounterStrike 产品运行时 `cs-runtime` | 唯一权威会话、60 Hz 固定步、暂停/失焦/退出/重开 | 单元测试、report、capture、launch、桌面窗口共用 `SessionDescriptor` + `CsRuntime` | 通过（见 ACCEPTANCE.md 实测数据） |

## 材质状态记录

| 来源 | 判定 | 场景/渲染表现 | 是否独立保留 |
|---|---|---|---|
| worldspawn 普通贴图 | `Opaque`/`Masked` 按 WAD 纹理 alpha | 普通 alpha 或 0.5 cutoff | 与普通刷子实体按贴图合批 |
| `func_illusionary` + `rendermode=5` | `Additive`，alpha=`renderamt/255` | 独立材质，不写深度、`LESS_EQUAL` 深度测试、在 opaque 后绘制 | 每个模型独立对象，Havana 10 个实体 / 60 面 |
| 其他刷子实体（`func_wall`、`func_door` 等） | 按 `rendermode` 保留：0 普通按贴图 `Opaque`/`Masked` 合批；2/4 为独立 `Alpha`（`renderamt/255`）；5 为 `Additive` | 几何保留，mode2/4/5 各自分桶，避免同纹理多状态丢失；不再误记为不支持而丢弃 | 通过；mode2/4 独立材质使对象数上升并已计入报告 |
| `sky` 贴图面 / `worldspawn.skyname` | `MaterialKind::Sky` 仅作场景分类与资产归属；worldspawn `skyname` 提取并核对六向 `gfx/env/<name>{ft,bk,lf,rt,up,dn}.tga` | 天空面不按普通几何绘制，由 `SceneSky` 程序化六向环境 pass 覆盖；旋转随相机、平移无视差、不写 object id/深度 | 环境 pass 通过；真实 TGA 解码为 cubemap 与缺方向渲染夹具尚未实现 |
| `clip`/`aaatrigger`/`null`/`origin` | 工具面 | 排除并记入 `AssetReport.issues` | 不进入场景 |