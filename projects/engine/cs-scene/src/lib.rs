//! CounterStrike 产品场景装配。
//!
//! 本 crate 把 `cs-assets` 的只读资源映射为稳定资产身份、场景使用身份和绘制对象；
//! 不直接调用 GPU，也不持有设备句柄。

use std::{collections::BTreeMap, fmt::Write as _, sync::Arc};

use cs_assets::{
    AssetError, AssetReport, LoadedMap, MapLightmapAnimation, MapTexture, MaterialKind, MeshVertex, TextureKind,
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

/// 模型定义身份：逻辑地图 + BSP 模型编号 + 实体来源，不含安装目录绝对路径。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModelKey {
    pub map_identity: String,
    pub source_model: usize,
    pub entity_source: String,
}

/// 一个 BSP 模型定义可被多个材质使用/实例（`SceneObject`）引用。
#[derive(Debug, Clone)]
pub struct ModelDefinition {
    pub key: ModelKey,
    pub object_ids: Vec<SceneObjectId>,
    pub face_indices: Vec<usize>,
}

/// 逻辑对象注册表：64 位稳定身份到场景下标，以及碰撞消解后的 GPU `u32` 渲染编号回查。
#[derive(Debug, Clone, Default)]
pub struct SceneRegistry {
    by_id: BTreeMap<SceneObjectId, usize>,
    by_render_id: BTreeMap<u32, SceneObjectId>,
}

impl SceneRegistry {
    pub fn object_index(&self, id: SceneObjectId) -> Option<usize> {
        self.by_id.get(&id).copied()
    }

    pub fn object_id_for_render(&self, render_id: u32) -> Option<SceneObjectId> {
        self.by_render_id.get(&render_id).copied()
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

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
    /// 碰撞消解后的 GPU 对象编号（非 0）；只能经 [`SceneRegistry`] 回查逻辑身份。
    pub render_id: u32,
    /// 模型定义身份；同一模型可由多个材质使用/实例引用。
    pub model_key: ModelKey,
    pub mesh_index: usize,
    pub source_model: usize,
    /// 实例可见性，不属于模型或材质资源定义。
    pub visible: bool,
    pub entity_class: String,
    /// 材质使用层；资产身份、使用身份与材质语义彼此分离。
    pub material: MaterialKind,
    /// 材质不透明度（0..=1），加法混合来自实体 `renderamt/255`。
    pub opacity: f32,
    /// 纹理资产身份；天空材质没有实体纹理。
    pub texture_asset: Option<AssetId>,
    pub texture_use: Option<SceneObjectId>,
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
    pub model_definitions: Vec<ModelDefinition>,
    pub registry: SceneRegistry,
    pub asset_report: AssetReport,
    /// 资源平均色（+X,-X,+Y,-Y,+Z,-Z）；无天空资源时为 None。
    pub sky_colors: Option<[[f32; 3]; 6]>,
    /// 六向天空水平图集（宽=6*单面宽，高=单面高，RGBA8）。
    pub sky_atlas: Option<(u32, u32, Vec<u8>)>,
}

impl Scene {
    /// 从只读地图建立场景；每个模型定义、材质使用和逻辑对象都获得稳定身份。
    pub fn from_map(map: LoadedMap) -> Self {
        let textures: Vec<SceneTexture> = map.textures.iter().map(scene_texture).collect();
        let mut objects: Vec<SceneObject> = map
            .meshes
            .iter()
            .enumerate()
            .map(|(mesh_index, mesh)| {
                let texture = mesh.texture_index.map(|index| &textures[index]);
                let model_key = ModelKey {
                    map_identity: map.name.clone(),
                    source_model: mesh.source_model,
                    entity_source: mesh.entity_class.clone(),
                };
                // 逻辑对象身份只由地图、模型、实体和源面集合派生；材质、可见性、
                // 纹理内容修订和枚举下标都不能改写逻辑身份，它们由 content_revision 记录。
                let mut identity_faces = mesh.face_indices.clone();
                identity_faces.sort_unstable();
                let mut face_bytes = Vec::with_capacity(identity_faces.len() * 8);
                for face in &identity_faces {
                    face_bytes.extend_from_slice(&(*face as u64).to_le_bytes());
                }
                let id = SceneObjectId(stable_id(&[
                    map.name.as_bytes(),
                    b"object-v3",
                    &(mesh.source_model as u64).to_le_bytes(),
                    mesh.entity_class.as_bytes(),
                    &face_bytes,
                ]));
                SceneObject {
                    id,
                    render_id: 0,
                    model_key,
                    mesh_index,
                    source_model: mesh.source_model,
                    visible: true,
                    entity_class: mesh.entity_class.clone(),
                    material: mesh.material,
                    opacity: if matches!(mesh.material, MaterialKind::Additive | MaterialKind::Alpha) {
                        mesh.opacity
                    } else {
                        1.0
                    },
                    texture_asset: texture.map(|tex| tex.asset_id),
                    texture_use: texture.map(|tex| tex.scene_use_id),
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
        // 对象、模型定义与渲染编号都不依赖输入桶顺序，打乱批次后身份保持一致。
        objects.sort_by_key(|object| object.id);
        let registry = assign_render_ids(&mut objects);
        let mut definitions: BTreeMap<ModelKey, ModelDefinition> = BTreeMap::new();
        for object in &objects {
            let definition = definitions
                .entry(object.model_key.clone())
                .or_insert_with(|| ModelDefinition {
                    key: object.model_key.clone(),
                    object_ids: Vec::new(),
                    face_indices: Vec::new(),
                });
            definition.object_ids.push(object.id);
            definition.face_indices.extend(object.face_indices.iter().copied());
        }
        let mut model_definitions: Vec<ModelDefinition> = definitions.into_values().collect();
        for definition in &mut model_definitions {
            definition.object_ids.sort();
            definition.face_indices.sort_unstable();
            definition.face_indices.dedup();
        }
        let asset_report = map.report.clone();
        let sky_colors = map.sky_colors;
        let sky_atlas = map.sky_atlas;
        Self {
            name: map.name,
            spawn_eye: map.spawn_eye,
            spawn_yaw_rad: map.spawn_yaw_rad,
            bounds: map.bounds,
            textures,
            objects,
            model_definitions,
            registry,
            asset_report,
            sky_colors,
            sky_atlas,
        }
    }

    /// 严格检查场景完整性；不完整时返回结构化错误。
    pub fn validate_strict(&self) -> Result<(), AssetError> {
        if self.asset_report.classified_faces() != Some(self.asset_report.source_faces) {
            return Err(AssetError::strict(format!(
                "面分类计数不平衡：source={} accepted={} excluded={} missing={} unsupported={} invalid={}",
                self.asset_report.source_faces,
                self.asset_report.accepted_faces,
                self.asset_report.excluded_faces,
                self.asset_report.missing_resources,
                self.asset_report.unsupported_features,
                self.asset_report.invalid_references
            )));
        }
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
        let known_textures: std::collections::HashSet<AssetId> =
            self.textures.iter().map(|tex| tex.asset_id).collect();
        let use_by_asset: std::collections::HashMap<AssetId, SceneObjectId> = self
            .textures
            .iter()
            .map(|tex| (tex.asset_id, tex.scene_use_id))
            .collect();
        let mut seen_ids = std::collections::HashSet::new();
        let mut seen_render_ids = std::collections::HashSet::new();
        let mut seen_faces = std::collections::HashSet::new();
        for (index, object) in self.objects.iter().enumerate() {
            if !seen_ids.insert(object.id) || self.registry.object_index(object.id) != Some(index) {
                return Err(AssetError::strict(format!(
                    "对象 {:016x} 的稳定身份重复或未登记到对象注册表",
                    object.id.0
                )));
            }
            if object.render_id == 0
                || !seen_render_ids.insert(object.render_id)
                || self.registry.object_id_for_render(object.render_id) != Some(object.id)
            {
                return Err(AssetError::strict(format!(
                    "对象 {:016x} 的 GPU 渲染编号 {} 无效、重复或无法回查",
                    object.id.0, object.render_id
                )));
            }
            if object.vertices.is_empty() || object.vertices.len() % 3 != 0 {
                return Err(AssetError::strict(format!(
                    "对象 {:016x} 不是有效三角形列表",
                    object.id.0
                )));
            }
            if !object.local_aabb.is_valid()
                || !object
                    .vertices
                    .iter()
                    .all(|v| v.position.iter().all(|c| c.is_finite()))
            {
                return Err(AssetError::strict(format!(
                    "对象 {:016x} 含非有限几何数据",
                    object.id.0
                )));
            }
            if !object.opacity.is_finite() || !(0.0..=1.0).contains(&object.opacity) {
                return Err(AssetError::strict(format!(
                    "对象 {:016x} 材质不透明度非法",
                    object.id.0
                )));
            }
            match (object.material, object.texture_asset) {
                (MaterialKind::Sky, None) => {
                    if object.texture_use.is_some() {
                        return Err(AssetError::strict("天空对象不应引用纹理使用"));
                    }
                }
                (MaterialKind::Sky, Some(_)) => {
                    return Err(AssetError::strict("天空材质不应绑定实体纹理"));
                }
                (_, Some(asset)) => {
                    if !known_textures.contains(&asset) {
                        return Err(AssetError::strict(format!(
                            "对象 {:016x} 引用不存在的纹理资产",
                            object.id.0
                        )));
                    }
                    if object.texture_use != use_by_asset.get(&asset).copied() {
                        return Err(AssetError::strict(format!(
                            "对象 {:016x} 纹理使用身份与资产不匹配",
                            object.id.0
                        )));
                    }
                }
                (_, None) => {
                    return Err(AssetError::strict(format!(
                        "对象 {:016x} 缺少纹理资产",
                        object.id.0
                    )));
                }
            }
            for &face in &object.face_indices {
                if face >= self.asset_report.source_faces {
                    return Err(AssetError::strict(format!(
                        "对象 {:016x} 引用越界源面 {face}",
                        object.id.0
                    )));
                }
                if !seen_faces.insert(face) {
                    return Err(AssetError::strict(format!(
                        "源面 {face} 被多个绘制对象重复归属"
                    )));
                }
            }
        }
        if seen_faces.len() != self.asset_report.accepted_faces {
            return Err(AssetError::strict(format!(
                "已归属源面 {} 不等于 accepted {}",
                seen_faces.len(),
                self.asset_report.accepted_faces
            )));
        }
        let mut defined_objects = std::collections::HashSet::new();
        let mut defined_faces = std::collections::HashSet::new();
        for definition in &self.model_definitions {
            if definition.key.map_identity.is_empty() || definition.key.entity_source.is_empty() {
                return Err(AssetError::strict("模型定义缺少地图或实体来源身份"));
            }
            for &id in &definition.object_ids {
                if !defined_objects.insert(id) {
                    return Err(AssetError::strict(format!(
                        "对象 {:016x} 被多个模型定义重复引用",
                        id.0
                    )));
                }
                let Some(object) = self.objects.iter().find(|object| object.id == id) else {
                    return Err(AssetError::strict(format!(
                        "模型定义引用不存在的对象 {:016x}",
                        id.0
                    )));
                };
                if object.model_key != definition.key {
                    return Err(AssetError::strict(format!(
                        "对象 {:016x} 的模型身份与所属定义不一致",
                        id.0
                    )));
                }
            }
            for &face in &definition.face_indices {
                if !defined_faces.insert(face) {
                    return Err(AssetError::strict(format!(
                        "模型定义重复归属源面 {face}"
                    )));
                }
            }
        }
        if defined_objects.len() != self.objects.len() || defined_faces.len() != self.asset_report.accepted_faces {
            return Err(AssetError::strict(format!(
                "模型定义覆盖不完整：objects {}/{} faces {}/{}",
                defined_objects.len(),
                self.objects.len(),
                defined_faces.len(),
                self.asset_report.accepted_faces
            )));
        }
        Ok(())
    }

    /// 场景内容修订：几何集合、材质使用与纹理修订变化时才改变。
    pub fn content_revision(&self) -> u64 {
        let mut parts: Vec<u8> = Vec::new();
        parts.extend_from_slice(self.name.as_bytes());
        for object in &self.objects {
            parts.extend_from_slice(&object.id.0.to_le_bytes());
            parts.extend_from_slice(&object.render_id.to_le_bytes());
            parts.extend_from_slice(&object.revision.to_le_bytes());
            parts.extend_from_slice(&object.material.as_str().as_bytes());
            parts.extend_from_slice(&object.opacity.to_bits().to_le_bytes());
            parts.extend_from_slice(&object.vertices.len().to_le_bytes());
            parts.extend_from_slice(&(object.visible as u8).to_le_bytes());
            for value in object.transform.translation {
                parts.extend_from_slice(&value.to_bits().to_le_bytes());
            }
            parts.extend_from_slice(&object.transform.rotation_y_rad.to_bits().to_le_bytes());
            for value in object.transform.scale {
                parts.extend_from_slice(&value.to_bits().to_le_bytes());
            }
        }
        for texture in &self.textures {
            parts.extend_from_slice(&texture.asset_id.0.to_le_bytes());
            parts.extend_from_slice(&texture.revision.to_le_bytes());
        }
        stable_id(&[&parts])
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
            let texture = match obj.texture_asset {
                Some(asset) => format!("\"{:016x}\"", asset.0),
                None => "null".to_string(),
            };
            let _ = write!(
                s,
                "{{\"id\":\"{:016x}\",\"render_object_id\":{},\"model_map\":\"{}\",\"model\":{},\"entity_source\":\"{}\",\"visible\":{},\"mesh\":{},\"entity_class\":\"{}\",\"material\":\"{}\",\"opacity\":{:.6},\"vertices\":{},\"texture\":{},\"faces\":{},\"bounds\":{{\"min\":[{:.3},{:.3},{:.3}],\"max\":[{:.3},{:.3},{:.3}]}}}}",
                obj.id.0,
                obj.render_id,
                json_escape(&obj.model_key.map_identity),
                obj.source_model,
                json_escape(&obj.model_key.entity_source),
                obj.visible,
                obj.mesh_index,
                json_escape(&obj.entity_class),
                obj.material.as_str(),
                obj.opacity,
                obj.vertices.len(),
                texture,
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
            "\"source_faces\":{},\"accepted_faces\":{},\"excluded_faces\":{},\"missing_resources\":{},\"missing_sky_resources\":{},\"sky_atlas_loaded\":{},\"unsupported_features\":{},\"invalid_references\":{},\"renderable_meshes\":{},\"fullbright_faces\":{},\"sky_faces\":{},\"additive_faces\":{},\"models\":{},\"entity_models\":{},\"sky_name\":{},\"sky_texture_directions_present\":{},\"unclassified_faces\":{},\"complete\":{},\"strictly_valid\":{}",
            r.source_faces,
            r.accepted_faces,
            r.excluded_faces,
            r.missing_resources,
            r.missing_sky_resources,
            r.sky_atlas_loaded,
            r.unsupported_features,
            r.invalid_references,
            r.renderable_meshes,
            r.fullbright_faces,
            r.sky_faces,
            r.additive_faces,
            r.models,
            r.entity_models,
            r.sky_name
                .as_ref()
                .map(|name| format!("\"{}\"", name.replace('"', "\\\"")))
                .unwrap_or_else(|| "null".to_string()),
            r.sky_texture_directions_present,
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

/// 将 64 位逻辑身份折叠到非 0 的 u32 GPU 编号；发生截断碰撞时按确定性线性探测消解。
/// 回查只能走 `SceneRegistry::object_id_for_render`，不能把 GPU 编号当成逻辑 ID。
fn assign_render_ids(objects: &mut [SceneObject]) -> SceneRegistry {
    let mut registry = SceneRegistry::default();
    for (index, object) in objects.iter_mut().enumerate() {
        let mut candidate = ((object.id.0 >> 32) as u32) ^ (object.id.0 as u32);
        if candidate == 0 {
            candidate = 1;
        }
        while registry.by_render_id.contains_key(&candidate) {
            candidate = candidate.wrapping_add(1);
            if candidate == 0 {
                candidate = 1;
            }
        }
        object.render_id = candidate;
        registry.by_render_id.insert(candidate, object.id);
        registry.by_id.entry(object.id).or_insert(index);
    }
    registry
}

fn scene_texture(tex: &MapTexture) -> SceneTexture {
    // 资产身份只记录逻辑来源（WAD 文件名，不含安装目录绝对路径）、名称与尺寸；
    // 像素内容变化进入 content revision，而不是把资产身份或对象身份一起换掉。
    let wad_name = tex.source_wad.file_name().unwrap_or_default().to_string_lossy();
    let asset_id = AssetId(stable_id(&[
        tex.name.as_bytes(),
        &tex.width.to_le_bytes(),
        &tex.height.to_le_bytes(),
        wad_name.as_bytes(),
    ]));
    let scene_use_id = SceneObjectId(stable_id(&[b"use", &asset_id.0.to_le_bytes()]));
    let revision = stable_id(&[b"texture-content-v1", &tex.rgba.len().to_le_bytes(), tex.rgba.as_ref()]);
    SceneTexture {
        asset_id,
        scene_use_id,
        name: tex.name.clone(),
        width: tex.width,
        height: tex.height,
        kind: tex.kind,
        source_wad: tex.source_wad.clone(),
        revision,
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

#[cfg(test)]
mod tests {
    use super::*;
    use cs_assets::{MapMesh, MapTexture};
    use std::path::PathBuf;

    fn vertex(x: f32) -> MeshVertex {
        MeshVertex {
            position: [x, 0.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
            lightmap_uv: [0.0, 0.0],
            color: [1.0, 1.0, 1.0],
        }
    }

    fn mesh(source_model: usize, faces: Vec<usize>, material: MaterialKind, opacity: f32) -> MapMesh {
        let x = faces[0] as f32;
        MapMesh {
            source_model,
            entity_class: "func_wall".to_string(),
            texture_index: Some(0),
            material,
            opacity,
            vertices: Arc::from(vec![vertex(x), vertex(x + 0.1), vertex(x + 0.2)]),
            lightmap: None,
            lightmap_animation: None,
            local_aabb: cs_types::Aabb::from_min_max(Vec3::new(x, 0.0, 0.0), Vec3::new(x + 0.2, 0.0, 0.0)),
            face_indices: faces,
            revision: 1,
        }
    }

    fn loaded_map(wad: &str, rgba: Vec<u8>) -> LoadedMap {
        LoadedMap {
            name: "cs_test".to_string(),
            spawn_eye: Vec3::new(1.0, 2.0, 3.0),
            spawn_yaw_rad: 0.0,
            bounds: cs_types::Aabb::from_min_max(Vec3::ZERO, Vec3::new(4.0, 4.0, 4.0)),
            textures: vec![MapTexture {
                name: "wall".to_string(),
                width: 4,
                height: 4,
                rgba: Arc::from(rgba),
                kind: TextureKind::Opaque,
                source_wad: PathBuf::from(wad),
            }],
            meshes: vec![
                mesh(3, vec![0, 1], MaterialKind::Opaque, 1.0),
                mesh(3, vec![2, 3], MaterialKind::Alpha, 0.5),
            ],
            report: AssetReport {
                source_faces: 4,
                accepted_faces: 4,
                renderable_meshes: 2,
                models: 2,
                entity_models: 1,
                ..AssetReport::default()
            },
            sky_colors: None,
            sky_atlas: None,
        }
    }

    #[test]
    fn b05_b06_shared_model_definition_and_single_instance_override() {
        let scene = Scene::from_map(loaded_map("C:/olds/cstrike/gfxtest.wad", vec![64; 64]));
        scene.validate_strict().expect("shared model scene is valid");
        assert_eq!(scene.textures.len(), 1, "两个材质使用必须共享同一纹理资产");
        assert_eq!(scene.model_definitions.len(), 1, "两个实例共享一个模型定义");
        assert_eq!(scene.model_definitions[0].object_ids.len(), 2);
        assert_eq!(scene.registry.len(), 2);
        for object in &scene.objects {
            assert_eq!(scene.registry.object_index(object.id), scene.objects.iter().position(|o| o.id == object.id));
            assert_eq!(scene.registry.object_id_for_render(object.render_id), Some(object.id));
            assert_ne!(object.render_id, 0);
        }
        assert_ne!(scene.objects[0].render_id, scene.objects[1].render_id);

        let before = scene.content_revision();
        let target = scene.objects[0].id;
        let other = scene.objects[1].id;
        let before_other = scene.objects[1].clone();
        let mut changed = scene.clone();
        let index = changed.registry.object_index(target).unwrap();
        changed.objects[index].visible = false;
        changed.objects[index].material = MaterialKind::Alpha;
        changed.objects[index].opacity = 0.25;
        changed.objects[index].transform.translation = [9.0, 0.5, -2.0];
        changed.validate_strict().expect("approved material override remains valid");
        assert_eq!(changed.objects[index].id, target, "隐藏或改材质不改逻辑身份");
        assert_eq!(changed.object_for_test(target).render_id, scene.object_for_test(target).render_id);
        assert_eq!(changed.model_definitions[0].object_ids, scene.model_definitions[0].object_ids);
        assert_ne!(changed.content_revision(), before, "实例可见性/材质/变换进入内容修订");
        let other_after = changed.object_for_test(other);
        assert_eq!(other_after.visible, before_other.visible);
        assert_eq!(other_after.material, before_other.material);
        assert_eq!(other_after.opacity, before_other.opacity);
    }

    #[test]
    fn b07_shuffled_mesh_order_preserves_identity_and_render_lookup() {
        let base = loaded_map("C:/old/cstrike/gfxtest.wad", vec![64; 64]);
        let mut shuffled = base.clone();
        shuffled.meshes.reverse();
        let a = Scene::from_map(base);
        let b = Scene::from_map(shuffled);
        assert_eq!(a.objects.len(), b.objects.len());
        assert_eq!(a.content_revision(), b.content_revision());
        for object in &a.objects {
            let matched = b.objects.iter().find(|other| other.id == object.id).expect("logical id survives shuffle");
            assert_eq!(matched.render_id, object.render_id, "render lookup stable across bucket order");
            assert_eq!(matched.texture_asset, object.texture_asset);
            assert_eq!(matched.texture_use, object.texture_use);
            assert_eq!(b.registry.object_id_for_render(object.render_id), Some(object.id));
        }
        assert_eq!(a.model_definitions.len(), b.model_definitions.len());
        assert_eq!(a.model_definitions[0].object_ids, b.model_definitions[0].object_ids);
        assert_eq!(a.model_definitions[0].face_indices, b.model_definitions[0].face_indices);
    }

    #[test]
    fn b09_install_path_migration_does_not_change_scene_identity() {
        let a = Scene::from_map(loaded_map("C:/old/steam/cstrike/gfxtest.wad", vec![64; 64]));
        let b = Scene::from_map(loaded_map("D:/moved root/cstrike/gfxtest.wad", vec![64; 64]));
        assert_eq!(a.content_revision(), b.content_revision());
        assert_eq!(a.textures[0].asset_id, b.textures[0].asset_id);
        assert_eq!(a.textures[0].scene_use_id, b.textures[0].scene_use_id);
        assert_eq!(a.textures[0].revision, b.textures[0].revision);
        assert_eq!(a.model_definitions.len(), b.model_definitions.len());
        for object in &a.objects {
            let matched = b.objects.iter().find(|other| other.id == object.id).expect("id independent of install path");
            assert_eq!(matched.render_id, object.render_id);
            assert_eq!(matched.texture_use, object.texture_use);
        }
    }

    #[test]
    fn b09_same_name_and_size_texture_content_changes_revision_not_identity() {
        let a = Scene::from_map(loaded_map("C:/old/cstrike/gfxtest.wad", vec![64; 64]));
        let mut changed_pixels = vec![64; 64];
        changed_pixels[63] = 200;
        let b = Scene::from_map(loaded_map("C:/old/cstrike/gfxtest.wad", changed_pixels));
        assert_eq!(a.textures[0].asset_id, b.textures[0].asset_id);
        assert_eq!(a.textures[0].scene_use_id, b.textures[0].scene_use_id);
        assert_ne!(a.textures[0].revision, b.textures[0].revision);
        assert_eq!(a.objects.iter().map(|o| o.id).collect::<Vec<_>>(), b.objects.iter().map(|o| o.id).collect::<Vec<_>>());
        assert_eq!(a.objects.iter().map(|o| o.render_id).collect::<Vec<_>>(), b.objects.iter().map(|o| o.render_id).collect::<Vec<_>>());
        assert_ne!(a.content_revision(), b.content_revision(), "内容修订必须反映纹理像素变化");
        b.validate_strict().expect("changed texture content scene remains valid");
    }

    impl Scene {
        fn object_for_test(&self, id: SceneObjectId) -> &SceneObject {
            &self.objects[self.registry.object_index(id).expect("registered object")]
        }
    }
}
