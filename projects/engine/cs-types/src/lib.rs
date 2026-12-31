//! CounterStrike 产品层公共类型。
//!
//! 这里只放产品内部稳定的数据与错误类型，不依赖窗口、GPU、Sparkle 运行时或任何渲染后端。

use std::{fmt, path::PathBuf};

/// CounterStrike 产品错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetError {
    /// 文件系统错误，尽量保留发生错误的路径。
    Io {
        path: Option<PathBuf>,
        message: String,
    },
    /// 输入格式损坏或不受支持。
    Format(String),
    /// 安装目录不符合 Half-Life / Counter-Strike 布局。
    Install(String),
    /// 严格模式发现不完整或空场景。
    Strict(String),
}

impl AssetError {
    pub fn format(message: impl Into<String>) -> Self {
        Self::Format(message.into())
    }

    pub fn install(message: impl Into<String>) -> Self {
        Self::Install(message.into())
    }

    pub fn strict(message: impl Into<String>) -> Self {
        Self::Strict(message.into())
    }

    pub fn io(path: impl Into<PathBuf>, error: &std::io::Error) -> Self {
        Self::Io {
            path: Some(path.into()),
            message: error.to_string(),
        }
    }
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io {
                path: Some(path),
                message,
            } => write!(f, "IO {}: {message}", path.display()),
            Self::Io {
                path: None,
                message,
            } => write!(f, "IO: {message}"),
            Self::Format(message) => f.write_str(message),
            Self::Install(message) => f.write_str(message),
            Self::Strict(message) => write!(f, "strict validation: {message}"),
        }
    }
}

impl std::error::Error for AssetError {}

/// 产品统一三维向量。GoldSrc 解析后使用米制右手坐标系。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn from_array(v: [f32; 3]) -> Self {
        Self::new(v[0], v[1], v[2])
    }

    pub fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    pub fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }

    pub fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }

    pub fn scale(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k, self.z * k)
    }

    pub fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    pub fn cross(self, rhs: Self) -> Self {
        Self::new(
            self.y * rhs.z - self.z * rhs.y,
            self.z * rhs.x - self.x * rhs.z,
            self.x * rhs.y - self.y * rhs.x,
        )
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 1e-6 {
            self.scale(1.0 / len)
        } else {
            Self::ZERO
        }
    }
}

/// 轴对齐包围盒。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub const fn from_min_max(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    pub fn union(self, rhs: Self) -> Self {
        Self {
            min: Vec3::new(
                self.min.x.min(rhs.min.x),
                self.min.y.min(rhs.min.y),
                self.min.z.min(rhs.min.z),
            ),
            max: Vec3::new(
                self.max.x.max(rhs.max.x),
                self.max.y.max(rhs.max.y),
                self.max.z.max(rhs.max.z),
            ),
        }
    }

    pub fn extend_point(self, p: Vec3) -> Self {
        self.union(Self::from_min_max(p, p))
    }

    pub fn extents(self) -> Vec3 {
        self.max.sub(self.min)
    }

    pub fn center(self) -> Vec3 {
        self.min.add(self.max).scale(0.5)
    }

    pub fn is_valid(self) -> bool {
        self.min.x <= self.max.x && self.min.y <= self.max.y && self.min.z <= self.max.z
    }
}

/// 贴图用途。普通贴图永远不因为索引值被擅自透明化。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureKind {
    Opaque,
    Masked,
}

impl TextureKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Opaque => "opaque",
            Self::Masked => "masked",
        }
    }
}

/// 材质使用层：同一纹理可因实体渲染模式或天空语义而获得不同材质。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaterialKind {
    Opaque,
    Masked,
    Alpha,
    Additive,
    Sky,
}

impl MaterialKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Opaque => "opaque",
            Self::Masked => "masked",
            Self::Alpha => "alpha",
            Self::Additive => "additive",
            Self::Sky => "sky",
        }
    }
}

/// 与渲染后端无关的网格顶点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// 原始平铺 UV，不在这里取模。
    pub uv: [f32; 2],
    /// 光照图局部 UV，范围通常为 [0,1]。
    pub lightmap_uv: [f32; 2],
    /// 从 BSP Lightmap 采样得到的线性 RGB；无 Lightmap 时为全亮。
    pub color: [f32; 3],
}

/// 单个面的分类诊断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetIssue {
    pub face_index: Option<usize>,
    pub code: String,
    pub message: String,
}

/// 资产覆盖报告。每个 `source_faces` 中的面必须有且只有一个最终分类。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AssetReport {
    pub source_faces: usize,
    pub accepted_faces: usize,
    pub excluded_faces: usize,
    pub missing_resources: usize,
    pub unsupported_features: usize,
    pub invalid_references: usize,
    pub renderable_meshes: usize,
    pub fullbright_faces: usize,
    /// 天空语义面：计入 accepted，不按普通不透明世界材质处理。
    pub sky_faces: usize,
    /// 加法混合实体面：计入 accepted，保留独立材质使用。
    pub additive_faces: usize,
    /// BSP 中声明的模型数量（含世界模型 0 与刷子实体模型）。
    pub models: usize,
    pub entity_models: usize,
    /// worldspawn 的 skyname；缺失时不启用天空资源诊断。
    pub sky_name: Option<String>,
    /// 在 cstrike/valve `gfx/env` 中实际找到的天空方向贴图数量（0..=6）。
    pub sky_texture_directions_present: usize,
    /// 天空资源缺失/不可解码计数；不参与源面五类分类求和。
    pub missing_sky_resources: usize,
    /// 六向天空图集是否已完整解码并装配。
    pub sky_atlas_loaded: bool,
    pub issues: Vec<AssetIssue>,
}

impl AssetReport {
    /// 五类互斥分类之和；溢出时返回 `None`，不得回绕成“已完整分类”。
    pub fn classified_faces(&self) -> Option<usize> {
        self.accepted_faces
            .checked_add(self.excluded_faces)?
            .checked_add(self.missing_resources)?
            .checked_add(self.unsupported_features)?
            .checked_add(self.invalid_references)
    }

    /// 分类计数是否严格等于源面总数。
    pub fn classification_balanced(&self) -> bool {
        self.classified_faces() == Some(self.source_faces)
    }

    pub fn unclassified_faces(&self) -> usize {
        match self.classified_faces() {
            Some(classified) if classified <= self.source_faces => self.source_faces - classified,
            _ => 0,
        }
    }

    pub fn is_complete(&self) -> bool {
        self.classification_balanced()
    }

    pub fn is_strictly_valid(&self) -> bool {
        self.is_complete()
            && self.source_faces > 0
            && self.renderable_meshes > 0
            && self.missing_resources == 0
            && self.unsupported_features == 0
            && self.invalid_references == 0
            && self.missing_sky_resources == 0
            && self
                .sky_name
                .as_ref()
                .map(|name| !name.is_empty() && self.sky_texture_directions_present == 6 && self.sky_atlas_loaded)
                .unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_report() -> AssetReport {
        AssetReport {
            source_faces: 7,
            accepted_faces: 6,
            excluded_faces: 1,
            missing_resources: 0,
            unsupported_features: 0,
            invalid_references: 0,
            renderable_meshes: 1,
            fullbright_faces: 0,
            sky_faces: 1,
            additive_faces: 0,
            models: 1,
            entity_models: 0,
            sky_name: Some("green".to_string()),
            sky_texture_directions_present: 6,
            missing_sky_resources: 0,
            sky_atlas_loaded: true,
            issues: Vec::new(),
        }
    }

    #[test]
    fn classification_overcount_and_overflow_never_report_complete() {
        let mut report = valid_report();
        assert!(report.classification_balanced());
        assert_eq!(report.unclassified_faces(), 0);
        assert!(report.is_complete());
        report.accepted_faces += 1;
        assert_eq!(report.classified_faces(), Some(8));
        assert!(!report.classification_balanced());
        assert_eq!(report.unclassified_faces(), 0, "overcount must not wrap to a positive remainder");
        assert!(!report.is_complete());
        report.accepted_faces = usize::MAX;
        assert_eq!(report.classified_faces(), None);
        assert!(!report.classification_balanced());
        assert!(!report.is_complete());
    }

    #[test]
    fn strict_validity_requires_complete_sky_atlas_and_zero_missing_sky_resources() {
        let mut report = valid_report();
        assert!(report.is_strictly_valid());
        report.sky_atlas_loaded = false;
        assert!(!report.is_strictly_valid());
        report.sky_atlas_loaded = true;
        report.missing_sky_resources = 1;
        assert!(!report.is_strictly_valid());
        report.missing_sky_resources = 0;
        report.sky_texture_directions_present = 5;
        assert!(!report.is_strictly_valid());
        report.sky_texture_directions_present = 6;
        report.sky_name = None;
        assert!(report.is_strictly_valid(), "maps without skyname do not require sky assets");
        report.missing_sky_resources = 1;
        assert!(!report.is_strictly_valid(), "missing sky resources always fail strict validity");
    }
}
