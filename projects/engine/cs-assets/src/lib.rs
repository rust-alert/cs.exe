//! GoldSrc / Counter-Strike 只读资产读取入口。
//!
//! 本 crate 不依赖窗口、GPU、渲染顶点或 Sparkle Runtime。

pub mod bsp;
pub mod install;
pub mod palette;
pub mod wad;

pub use bsp::{
    LoadOptions, LoadedMap, MapLightmap, MapLightmapAnimation, MapLightmapLayer, MapMesh,
    MapTexture, light_style_intensity, light_style_intensity_at_step, load_bsp,
};
pub use cs_types::{Aabb, AssetError, AssetIssue, AssetReport, MaterialKind, MeshVertex, TextureKind, Vec3};
pub use install::{InstallLayout, discover_install, discover_map, resolve_install};

/// 打开安装、默认 WAD 集合，并加载指定地图。
pub fn load_map(
    layout: &InstallLayout,
    map_name: &str,
    options: LoadOptions,
) -> Result<LoadedMap, AssetError> {
    let map_path = discover_map(layout, map_name)?;
    let palette = palette::load(&layout.palette)?;
    let mut wads = wad::open_bundle(layout)?;
    load_bsp(&map_path, &mut wads, &palette, options)
}

/// 从安装根加载默认 Counter-Strike 地图。
pub fn boot_default_map(
    install_root: &std::path::Path,
    options: LoadOptions,
) -> Result<LoadedMap, AssetError> {
    let layout = resolve_install(install_root)?;
    load_map(&layout, "cs_italy", options)
}
