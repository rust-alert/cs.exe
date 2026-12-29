# cs-assets

只读 GoldSrc 资产层：

- 校验 `hl.exe`、`cstrike/`、`valve/gfx/palette.lmp` 布局；
- 解析 BSP v30 的实体、纹理名、面、边、顶点、texinfo、model 与逐面多 style Lightmap 块；
- 解析 WAD2/WAD3 的 miptex，并按纹理自身类别区分不透明与 `{` 遮罩；
- 输出与图形后端无关的 `MeshVertex`、AABB 和逐面覆盖报告。

`cs-assets` 不依赖窗口、GPU、`sparkle-harness` 或渲染器类型。严格模式拒绝空地图、缺资源、不支持项和无效引用；宽松模式保留地图并返回完整诊断。