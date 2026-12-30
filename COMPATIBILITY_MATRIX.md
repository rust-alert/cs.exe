# CounterStrike × 外部格式/运行时兼容性矩阵（CS7，2026-12-30）

本矩阵只记录本轮实际依据与本机核对到的范围。未在本机加载或对照的第三方项目不写成通过；未抄入任何 GPL 项目源码。官方 Valve 运行时动态截图与产品截图并排审看见 `E:\spark 花火引擎\.acceptance\cs7-external-dynamic\`；产品参考图只用于结构/消费核对，不作逐像素等价 oracle。

| 对象 | 本轮用途 | 实际对照范围 | 结论/边界 |
|---|---|---|---|
| Valve Half-Life SDK（`common/const.h`、`common/bspfile.h`、客户端实体渲染公开语义） | GoldSrc BSP 结构、`dmodel_t`、`TEX_SPECIAL`、`rendermode`、`RenderMod` 常量、sky/触发材质语义 | 按公开结构定义独立重写 Rust 解析；未拷贝 SDK 源码；本机真实 `cs_italy`/`cs_havana`/`cs_747` 内容交叉核对 | `dmodel_t` 64 字节；`rendermode=5` 为加法；`TEX_SPECIAL` 仅 sky 与触发/液体类工具；三图结构校验通过 |
| Valve 官方 Half-Life / Counter-Strike 运行时（本机 Steam 安装） | 官方外部动态画面参考 | `hl.exe` 文件版本 `1.1.1.1`、SHA256=`be7c061a2d36a3517c98412a06642f98985ab746e3d65c8d105d25b6ac77369c`；只读根文件镜像 + 内容目录 Junction，真实窗口标题 `Counter-Strike` 加载 `cs_italy`；DPI 感知 `PrintWindow` 客户区 1280×720，报告 `verify-external-reference.json`，产品/官方并排图 `side-by-side-product-vs-official.jpg` | **动态参考通过**：截图非空（161 色/57600 点、平均亮度 84.865、非黑 0.9922），并排可见同一意大利街巷的建筑窗口、栏杆、石墙、路面、屋顶和天空结构与贴图 |
| Xash3D FWGS | 天空 cubemap 投影与表面材质参考（只读源码，不拷入产品）；尝试作为外部动态参考 | 浅克隆 `E:\vmz 全栈开发\.acceptance\_refs\xash3d`，提交 `563c445fe5862524f71f11ad2f66f8563700ded1`；读取 `ref/common/ref_skybox.c` 的六面方向/轴选择与 s,t 投影及 `ref/gl/gl_rsurf.c` 的 `SURF_DRAWSKY` 与 `kRenderTrans*` 分支。另下载 FWGS continuous 的 Win32 amd64/i386 包实测：amd64 缺少 64 位 `cstrike/cl_dlls/client.dll`，i386 补齐 `steam_api.dll` 后加载本机客户端 DLL 发生 `0xC0000005` 崩溃，未产出画面 | 静态源码行为已对照；动态运行未成功，不作为自动 oracle，改用 Valve 官方运行时动态参考 |
| ReHLDS | 服务端运行时参考 | 浅克隆提交 `8305936010ccd038af7665a17527df5c53965f58`；tree 检索未发现客户端天空/材质渲染文件 | 仅确认服务端定位，不覆盖客户端渲染对照 |
| HLSDK Portable | `const.h` 渲染常量与客户端实体公开语义参考 | 浅克隆 `FWGS/hlsdk-portable`，提交 `1db250cfe37e5c4ade9405b236de33ce1db6d17e`；tree 确认 `common/const.h`、`cl_dll/entity.cpp`、`cl_dll/hl/hl_baseentity.cpp` 存在 | 仅核到文件身份与本机独立解析；未拷贝源码 |
| TrenchBroom | Half-Life FGD 的 `skyname` / `rendermode` 字段语义参考 | 浅克隆提交 `77c5b70941202f7ac8d1c0d47111de3bc63296aa`；读取 `HalfLife.fgd`：`rendermode` 0 Normal / 1 Color / 2 Texture / 3 Glow / 4 Solid / 5 Additive，`renderamt` 1..255，`func_illusionary` 使用 RenderFields；`GameConfig.cfg` 指向 `gfx/palette.lmp` | 已对照字段枚举；未运行编辑器 |
| Boost `sparkle-renderer`（`dev` `cb62a0cf410a73f42063e96ded70fb39a3d497c1`） | 正式三维场景渲染、DX12 驻留、生成捕获 PNG、六方向天空图集 pass、同 HWND 交换链原地 resize | 本机 DX12 测试与真实地图启动/捕获、外部窗口 resize 生命周期；产品固定到该修订 | 通过；`present_scene` 尺寸变更契约与窗口脚本通过；`cs-game` 正式依赖树不再含 `sparkle-harness` |
| Boost `sparkle-harness` | 仅作为验收测试驱动和只读观察（`Dx12Scene3dRenderer::render` 显式读回用于逐像素断言） | `cs-acceptance` 的 `dx12` 特性使用；不在 `cs-game` 正式依赖闭包 | 通过；launch 走 `present_scene`，`full_readbacks=0` |
| CounterStrike 产品运行时 `cs-runtime` | 唯一权威会话、60 Hz 固定步、暂停/失焦/退出/重开 | 单元测试、report、capture、launch、桌面窗口共用 `SessionDescriptor` + `CsRuntime` | 通过（见 ACCEPTANCE.md 实测数据） |

## 材质状态记录

| 来源 | 判定 | 场景/渲染表现 | 是否独立保留 |
|---|---|---|---|
| worldspawn 普通贴图 | `Opaque`/`Masked` 按 WAD 纹理 alpha | 普通 alpha 或 0.5 cutoff | 与普通刷子实体按贴图合批 |
| `func_illusionary` + `rendermode=5` | `Additive`，alpha=`renderamt/255` | 独立材质，不写深度、`LESS_EQUAL` 深度测试、在 opaque 后绘制 | 每个模型独立对象，Havana 10 个实体 / 60 面 |
| 其他刷子实体（`func_wall`、`func_door` 等） | 按 `rendermode` 保留：0 普通按贴图 `Opaque`/`Masked` 合批；2/4 为独立 `Alpha`（`renderamt/255`）；5 为 `Additive` | 几何保留，mode2/4/5 各自分桶，避免同纹理多状态丢失；不再误记为不支持而丢弃 | 通过；mode2/4 独立材质使对象数上升并已计入报告 |
| `sky` 贴图面 / `worldspawn.skyname` | `MaterialKind::Sky` 仅作场景分类与资产归属；worldspawn `skyname` 提取并核对六向 `gfx/env/<name>{ft,bk,lf,rt,up,dn}.tga`；资产层解码未压缩 24/32 位 TGA 并组成六面水平 RGBA8 图集（平均色回退） | 天空面不按普通几何绘制，由 `SceneSky` 六向环境 pass 按方向选择图集 tile 逐像素采样；旋转随相机、平移无视差、不写 object id/深度 | 六向图集真实采样与非法形状拒绝通过；缺方向以资产诊断拒绝 strict，回退颜色仍可绘制 |
| `clip`/`aaatrigger`/`null`/`origin` | 工具面 | 排除并记入 `AssetReport.issues` | 不进入场景 |