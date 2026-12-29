//! CounterStrike 产品场景装配。
//!
//! 本 crate 把 `cs-assets` 的只读资源映射为稳定资产身份、场景使用身份和绘制对象；
//! 不直接调用 GPU，也不持有设备句柄。

use std::{fmt::Write as _, sync::Arc};

use cs_assets::{
    AssetError, AssetReport, LoadedMap, MapLightmapAnimation, MapTexture, MeshVertex, TextureKind,
    Vec3,
};

mod resources;
pub use resources::*;

/// 资产定义身份。由来源与内容派生，不依赖加载顺序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AssetId(pub u64);

/// 场景内使用身份。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SceneObjectId(pub u64);

/// 世界变换。当前地图静态几何使用单位变换。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub translation: [f32; 3],
    pub rotation_y_rad: f32,
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: [0.0; 3],
            rotation_y_rad: 0.0,
            scale: [1.0; 3],
        }
    }
}

impl Transform {
    pub const IDENTITY: Self = Self {
        translation: [0.0; 3],
        rotation_y_rad: 0.0,
        scale: [1.0; 3],
    };
}

/// 场景纹理资源。
#[derive(Debug, Clone)]
pub struct SceneTexture {
    pub asset_id: AssetId,
    pub scene_use_id: SceneObjectId,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub kind: TextureKind,
    pub source_wad: std::path::PathBuf,
    pub revision: u64,
    pub rgba: Arc<[u8]>,
}

/// 对象级 Lightmap 图集（RGBA8，线性光照值已按显示伽马/曝光展开）。
#[derive(Debug, Clone)]
pub struct SceneLightmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

/// 可绘制场景对象。它引用资产定义，不持有 GPU 句柄。
#[derive(Debug, Clone)]
pub struct SceneObject {
    pub id: SceneObjectId,
    pub mesh_index: usize,
    pub texture_asset: AssetId,
    pub texture_use: SceneObjectId,
    pub revision: u64,
    pub transform: Transform,
    pub vertices: Arc<[MeshVertex]>,
    pub lightmap: Option<SceneLightmap>,
    /// 多 style 原始 Lightmap 层；存在标准动画样式时由呈现层按时间合成。
    pub lightmap_animation: Option<MapLightmapAnimation>,
    pub local_aabb: cs_types::Aabb,
    pub face_indices: Vec<usize>,
}

/// 已装配场景。
#[derive(Debug, Clone)]
pub struct Scene {
    pub name: String,
    pub spawn_eye: Vec3,
    pub spawn_yaw_rad: f32,
    pub bounds: cs_types::Aabb,
    pub textures: Vec<SceneTexture>,
    pub objects: Vec<SceneObject>,
    pub asset_report: AssetReport,
}

impl Scene {
    /// 从只读地图建立场景；每个网格和纹理都获得稳定身份。
    pub fn from_map(map: LoadedMap) -> Self {
        let textures: Vec<SceneTexture> = map.textures.iter().map(scene_texture).collect();
        let objects = map
            .meshes
            .iter()
            .enumerate()
            .map(|(mesh_index, mesh)| {
                let tex = &textures[mesh.texture_index];
                SceneObject {
                    id: SceneObjectId(stable_id(&[
                        map.name.as_bytes(),
                        b"object",
                        &mesh_index.to_le_bytes(),
                        &tex.asset_id.0.to_le_bytes(),
                    ])),
                    mesh_index,
                    texture_asset: tex.asset_id,
                    texture_use: tex.scene_use_id,
                    revision: mesh.revision,
                    transform: Transform::IDENTITY,
                    vertices: Arc::clone(&mesh.vertices),
                    lightmap: mesh.lightmap.as_ref().map(|lightmap| SceneLightmap {
                        width: lightmap.width,
                        height: lightmap.height,
                        rgba: Arc::clone(&lightmap.rgba),
                    }),
                    lightmap_animation: mesh.lightmap_animation.clone(),
                    local_aabb: mesh.local_aabb,
                    face_indices: mesh.face_indices.clone(),
                }
            })
            .collect();
        let asset_report = map.report.clone();
        Self {
            name: map.name,
            spawn_eye: map.spawn_eye,
            spawn_yaw_rad: map.spawn_yaw_rad,
            bounds: map.bounds,
            textures,
            objects,
            asset_report,
        }
    }

    /// 严格检查场景完整性；不完整时返回结构化错误。
    pub fn validate_strict(&self) -> Result<(), AssetError> {
        if !self.asset_report.is_complete() {
            return Err(AssetError::strict(format!(
                "{} 个输入面未分类",
                self.asset_report.unclassified_faces()
            )));
        }
        if self.objects.is_empty() {
            return Err(AssetError::strict("场景没有可绘制对象"));
        }
        if self.asset_report.missing_resources > 0 {
            return Err(AssetError::strict(format!(
                "缺少 {} 个资源",
                self.asset_report.missing_resources
            )));
        }
        if self.asset_report.unsupported_features > 0 {
            return Err(AssetError::strict(format!(
                "存在 {} 个不支持特性",
                self.asset_report.unsupported_features
            )));
        }
        if self.asset_report.invalid_references > 0 {
            return Err(AssetError::strict(format!(
                "存在 {} 个无效引用",
                self.asset_report.invalid_references
            )));
        }
        Ok(())
    }

    /// 供报告或哈希使用的稳定摘要。
    pub fn digest(&self) -> String {
        let mut s = String::new();
        let _ = write!(
            s,
            "{}:{}:{}:{}:{}",
            self.name,
            self.objects.len(),
            self.textures.len(),
            self.asset_report.source_faces,
            self.asset_report.accepted_faces
        );
        for obj in &self.objects {
            let _ = write!(s, "|{:016x}:{}", obj.id.0, obj.vertices.len());
        }
        s
    }

    /// 场景与资产报告 JSON。
    pub fn report_json(&self) -> String {
        let mut s = String::new();
        s.push('{');
        let _ = write!(
            s,
            "\"name\":\"{}\",\"objects\":{},\"textures\":{},\"spawn_eye\":[{:.4},{:.4},{:.4}],\"spawn_yaw_rad\":{:.6},\"bounds\":{{\"min\":[{:.4},{:.4},{:.4}],\"max\":[{:.4},{:.4},{:.4}]}},\"objects_detail\":[",
            json_escape(&self.name),
            self.objects.len(),
            self.textures.len(),
            self.spawn_eye.x,
            self.spawn_eye.y,
            self.spawn_eye.z,
            self.spawn_yaw_rad,
            self.bounds.min.x,
            self.bounds.min.y,
            self.bounds.min.z,
            self.bounds.max.x,
            self.bounds.max.y,
            self.bounds.max.z
        );
        for (i, obj) in self.objects.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"id\":\"{:016x}\",\"mesh\":{},\"vertices\":{},\"texture\":\"{:016x}\",\"faces\":{},\"bounds\":{{\"min\":[{:.3},{:.3},{:.3}],\"max\":[{:.3},{:.3},{:.3}]}}}}",
                obj.id.0,
                obj.mesh_index,
                obj.vertices.len(),
                obj.texture_asset.0,
                obj.face_indices.len(),
                obj.local_aabb.min.x,
                obj.local_aabb.min.y,
                obj.local_aabb.min.z,
                obj.local_aabb.max.x,
                obj.local_aabb.max.y,
                obj.local_aabb.max.z
            );
        }
        s.push_str("],");
        s.push_str("\"asset_report\":{");
        let r = &self.asset_report;
        let _ = write!(
            s,
            "\"source_faces\":{},\"accepted_faces\":{},\"excluded_faces\":{},\"missing_resources\":{},\"unsupported_features\":{},\"invalid_references\":{},\"renderable_meshes\":{},\"fullbright_faces\":{},\"unclassified_faces\":{},\"complete\":{},\"strictly_valid\":{}",
            r.source_faces,
            r.accepted_faces,
            r.excluded_faces,
            r.missing_resources,
            r.unsupported_features,
            r.invalid_references,
            r.renderable_meshes,
            r.fullbright_faces,
            r.unclassified_faces(),
            r.is_complete(),
            r.is_strictly_valid()
        );
        s.push_str("},\"issues\":[");
        for (i, issue) in r.issues.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push('{');
            let _ = write!(
                s,
                "\"face\":{},\"code\":\"{}\",\"message\":\"{}\"",
                issue
                    .face_index
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "null".to_string()),
                json_escape(&issue.code),
                json_escape(&issue.message)
            );
            s.push('}');
        }
        s.push_str("]}");
        s
    }
}

fn scene_texture(tex: &MapTexture) -> SceneTexture {
    let asset_id = AssetId(stable_id(&[
        tex.name.as_bytes(),
        &tex.width.to_le_bytes(),
        &tex.height.to_le_bytes(),
        tex.source_wad.to_string_lossy().as_bytes(),
    ]));
    let scene_use_id = SceneObjectId(stable_id(&[b"use", &asset_id.0.to_le_bytes()]));
    SceneTexture {
        asset_id,
        scene_use_id,
        name: tex.name.clone(),
        width: tex.width,
        height: tex.height,
        kind: tex.kind,
        source_wad: tex.source_wad.clone(),
        revision: 1,
        rgba: Arc::clone(&tex.rgba),
    }
}

fn stable_id(parts: &[&[u8]]) -> u64 {
    // FNV-1a 64-bit，足以作为本地缓存和报告中的稳定身份。
    let mut hash = 0xcbf29ce484222325u64;
    for part in parts {
        for byte in *part {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}
