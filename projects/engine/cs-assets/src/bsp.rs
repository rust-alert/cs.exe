//! GoldSrc BSP v30 世界几何读取。
//!
//! 输出与渲染后端无关的只读网格数据；每个输入面进入且只进入一个覆盖报告分类。

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use cs_types::{Aabb, AssetError, AssetIssue, AssetReport, MaterialKind, MeshVertex, TextureKind, Vec3};

use crate::{
    install::{InstallLayout, resolve_install},
    wad::{WadBundle, load_named_wads},
};

const UNIT_SCALE: f32 = 0.0254;

/// BSP 加载选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadOptions {
    /// 严格模式在空场景、缺资源、不支持项或无效引用时返回错误。
    pub strict: bool,
}

impl Default for LoadOptions {
    fn default() -> Self {
        Self { strict: true }
    }
}

/// 已加载地图：按纹理分组的只读网格、贴图像素与覆盖报告。
#[derive(Debug, Clone)]
pub struct LoadedMap {
    pub name: String,
    pub spawn_eye: Vec3,
    /// 产品坐标系下的出生朝向（弧度，yaw=0 朝 +Z），由 BSP 实体 `angles` 转换。
    pub spawn_yaw_rad: f32,
    pub bounds: Aabb,
    pub textures: Vec<MapTexture>,
    pub meshes: Vec<MapMesh>,
    pub report: AssetReport,
    /// 从 `skyname` 的六向 TGA 解码得到的平均线性色（+X,-X,+Y,-Y,+Z,-Z）。
    pub sky_colors: Option<[[f32; 3]; 6]>,
    /// 六向 TGA 组成水平图集（宽度=6*单面宽，高度=单面高，RGBA8，自左上角）。
    pub sky_atlas: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Debug, Clone)]
pub struct MapTexture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
    pub kind: TextureKind,
    pub source_wad: PathBuf,
}

#[derive(Debug, Clone)]
pub struct MapLightmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

/// 单个 GoldSrc light style 的原始线性 RGB 图集层（RGBA8，alpha=255）。
#[derive(Debug, Clone)]
pub struct MapLightmapLayer {
    pub style: u8,
    pub rgba: Arc<[u8]>,
}

/// 一个纹理桶的全部 Lightmap style 层；各层共享同一图集尺寸与顶点 UV。
#[derive(Debug, Clone)]
pub struct MapLightmapAnimation {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<MapLightmapLayer>,
}

impl MapLightmapAnimation {
    /// 按整数照明步合成显示光照图。`light_step` 每步为 0.1 秒（6 个 60Hz 逻辑步），
    /// 采样只做整数取模，禁止从秒数浮点反推逻辑索引。
    pub fn blend_rgba_at_step(&self, light_step: u64) -> Vec<u8> {
        let pixels = (self.width as usize).saturating_mul(self.height as usize);
        let mut out = vec![0u8; pixels * 4];
        if pixels == 0 {
            return out;
        }
        let weights: Vec<f32> = self
            .layers
            .iter()
            .map(|layer| light_style_intensity_at_step(layer.style, light_step))
            .collect();
        for pixel in 0..pixels {
            let mut rgb = [0.0f32; 3];
            for (layer, weight) in self.layers.iter().zip(weights.iter().copied()) {
                if weight == 0.0 {
                    continue;
                }
                let src = pixel * 4;
                for c in 0..3 {
                    rgb[c] += layer.rgba[src + c] as f32 / 255.0 * weight;
                }
            }
            let dst = pixel * 4;
            out[dst] = (expose_channel(rgb[0]) * 255.0).round() as u8;
            out[dst + 1] = (expose_channel(rgb[1]) * 255.0).round() as u8;
            out[dst + 2] = (expose_channel(rgb[2]) * 255.0).round() as u8;
            out[dst + 3] = 255;
        }
        out
    }

    /// 兼容旧调用：仅在这里由秒数换算为整数步，正式呈现必须使用 [`Self::blend_rgba_at_step`]。
    pub fn blend_rgba(&self, time_seconds: f32) -> Vec<u8> {
        let step = (time_seconds.max(0.0) / 0.1).floor() as u64;
        self.blend_rgba_at_step(step)
    }

    /// 是否包含随时间变化的 GoldSrc 标准闪烁/脉冲样式（1..=11）。
    pub fn has_animated_styles(&self) -> bool {
        self.layers
            .iter()
            .any(|layer| (1..=11).contains(&layer.style))
    }
}

/// GoldSrc 标准 light style 0..=11 的字符序列；每个字符持续 0.1 秒。
/// `'a'` 为全灭，`'m'` 为正常满亮，`'z'` 约为两倍过亮。
const STANDARD_LIGHT_STYLES: [&str; 12] = [
    "m",
    "mmnmmommommnonmmonqnmmo",
    "abcdefghijklmnopqrstuvwxyzyxwvutsrqponmlkjihgfedcba",
    "mmmmmaaaaammmmmaaaaaabcdefgabcdefg",
    "mamamamamama",
    "jklmnopqrstuvwxyzyxwvutsrqponmlkj",
    "nmonqnmomnmomomno",
    "mmmaaaabcdefgmmmmaaaammmaamm",
    "mmmaaammmaaammmabcdefaaaammmmabcdefmmmaaaa",
    "aaaaaaaazzzzzzzz",
    "mmamammmmammamamaaamammma",
    "abcdefghijklmnopqrrqponmlkjihgfedcba",
];

/// 某 light style 在整数照明步上的相对强度；32..=63 等开关灯样式离线默认点亮为 1。
pub fn light_style_intensity_at_step(style: u8, light_step: u64) -> f32 {
    if style == 0 {
        return 1.0;
    }
    let Some(pattern) = STANDARD_LIGHT_STYLES.get(style as usize) else {
        return 1.0;
    };
    let bytes = pattern.as_bytes();
    let step = light_step as usize % bytes.len();
    let level = bytes[step].saturating_sub(b'a') as f32;
    // 'm' 是第 12 个字母，对应正常 1.0 强度。
    level / 12.0
}

/// 兼容旧调用：由秒数定位到 0.1 秒照明步。正式呈现不经过此函数。
pub fn light_style_intensity(style: u8, time_seconds: f32) -> f32 {
    let step = (time_seconds.max(0.0) / 0.1).floor() as u64;
    light_style_intensity_at_step(style, step)
}

#[derive(Debug, Clone)]
pub struct MapMesh {
    /// 世界/实体模型索引（0 为世界模型）。
    pub source_model: usize,
    /// 刷子实体类名（世界模型为 `worldspawn`）。
    pub entity_class: String,
    /// 纹理资产索引；天空材质没有实体纹理。
    pub texture_index: Option<usize>,
    /// 材质使用层，不等同于纹理自身类别。
    pub material: MaterialKind,
    /// 材质不透明度（加法混合来自实体 `renderamt`）。
    pub opacity: f32,
    pub vertices: Arc<[MeshVertex]>,
    /// 默认时刻（t=0）的合成显示光照图。
    pub lightmap: Option<MapLightmap>,
    /// 原始多 style 层，供运行时按时间合成动态光照。
    pub lightmap_animation: Option<MapLightmapAnimation>,
    pub local_aabb: Aabb,
    pub face_indices: Vec<usize>,
    pub revision: u64,
}

#[derive(Clone, Copy)]
struct Lump {
    ofs: usize,
    len: usize,
}

#[derive(Clone, Copy)]
struct TexInfo {
    s_axis: [f32; 4],
    t_axis: [f32; 4],
    miptex: i32,
}

#[derive(Clone, Copy)]
struct Face {
    planenum: u16,
    side: i16,
    firstedge: i32,
    numedges: i16,
    texinfo: i16,
    styles: [u8; 4],
    lightofs: i32,
}

#[derive(Clone, Copy, Debug)]
struct BspModel {
    mins: [f32; 3],
    maxs: [f32; 3],
    origin: [f32; 3],
    headnode: [i32; 4],
    visleafs: i32,
    firstface: i32,
    numfaces: i32,
}

#[derive(Debug, Clone, Default)]
struct MapEntity {
    classname: String,
    properties: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BucketKey {
    texture: Option<String>,
    material: MaterialKind,
    opacity: u32,
    source_model: usize,
}

#[derive(Clone, Copy)]
struct TexCoordPx {
    s: f32,
    t: f32,
}

/// 读取 `.bsp` 并构建只读世界几何。
pub fn load_bsp(
    path: &Path,
    wads: &mut WadBundle,
    palette: &[u8],
    options: LoadOptions,
) -> Result<LoadedMap, AssetError> {
    let data = fs::read(path).map_err(|e| AssetError::io(path, &e))?;
    if data.len() < 4 {
        return Err(AssetError::format("BSP 过短"));
    }
    let version = i32::from_le_bytes(data[0..4].try_into().unwrap());
    if version != 30 {
        return Err(AssetError::format(format!(
            "仅支持 BSP v30，当前 v{version}"
        )));
    }

    let lumps = parse_lumps(&data)?;
    let entities = lump_str(&data, lumps[0])?;
    let parsed_entities = parse_entities(&entities);
    let entity_by_model = entity_model_map(&parsed_entities);
    if let Ok(layout) = resolve_install(install_root_from_map(path)) {
        let wad_names = parse_entity_wads(&entities);
        load_named_wads(wads, &layout, &wad_names, palette)?;
    } else if !parse_entity_wads(&entities).is_empty() {
        wads.push_failure("无法从地图路径推导 Half-Life 安装根，未加载 entity 声明的额外 WAD");
    }

    let tex_names = parse_texture_names(&data, lumps[2])?;
    let planes = parse_planes(&data, lumps[1])?;
    let vertices_gs = parse_vertices(&data, lumps[3])?;
    let texinfos = parse_texinfos(&data, lumps[6])?;
    let faces = parse_faces(&data, lumps[7])?;
    let lighting = parse_lighting(&data, lumps[8])?;
    let edges = parse_edges(&data, lumps[12])?;
    let surfedges = parse_surfedges(&data, lumps[13])?;
    let models = parse_models(&data, lumps[14])?;

    let spawn_gs = parse_spawn_origin(&entities).unwrap_or_else(|| {
        if let Some(m) = models.first() {
            [
                (m.mins[0] + m.maxs[0]) * 0.5,
                (m.mins[1] + m.maxs[1]) * 0.5,
                m.maxs[2] + 64.0,
            ]
        } else {
            [0.0, 0.0, 128.0]
        }
    });
    let spawn_eye = gs_to_vec(spawn_gs).add(Vec3::new(0.0, 1.6, 0.0));
    // GoldSrc yaw=0 朝 +X；产品坐标把 GoldSrc +Y 映射到 -Z，因此产品 yaw = GoldSrc yaw + 90°。
    let spawn_yaw_rad = (parse_spawn_yaw_deg(&entities) + 90.0).to_radians();

    let mut report = AssetReport {
        source_faces: faces.len(),
        models: models.len(),
        entity_models: models.len().saturating_sub(1),
        sky_name: parsed_entities
            .iter()
            .find(|entity| entity.classname == "worldspawn")
            .and_then(|entity| entity.properties.get("skyname").cloned())
            .filter(|name| !name.trim().is_empty()),
        ..AssetReport::default()
    };
    validate_entity_model_references(&parsed_entities, &models, &mut report);
    if let Some(sky_name) = report.sky_name.clone() {
        if let Ok(layout) = resolve_install(install_root_from_map(path)) {
            let missing = missing_sky_directions(&layout, &sky_name);
            report.sky_texture_directions_present = 6usize.saturating_sub(missing.len());
            for file in missing {
                report.missing_sky_resources += 1;
                report.issues.push(issue(
                    usize::MAX,
                    "missing_sky_texture",
                    format!("天空资源缺失：gfx/env/{file}"),
                ));
            }
        } else {
            report.missing_sky_resources += 1;
            report.issues.push(issue(
                usize::MAX,
                "sky_resource_unchecked",
                format!("无法定位安装根，未核对 skyname={sky_name} 的六向 TGA"),
            ));
        }
    }
    for failure in wads.failures() {
        report.issues.push(AssetIssue {
            face_index: None,
            code: "wad_load".to_string(),
            message: failure.clone(),
        });
    }

    // 每个源面只能归属一个 BSP 模型；模型区间重叠是结构错误，立即拒绝而不是保留先到 owner。
    let mut face_owner = vec![usize::MAX; faces.len()];
    for (model_index, model) in models.iter().enumerate() {
        if model.firstface < 0 || model.numfaces < 0 {
            report.invalid_references += 1;
            report.issues.push(AssetIssue {
                face_index: None,
                code: "invalid_model_range".to_string(),
                message: format!("模型 {model_index} 面区间为负"),
            });
            continue;
        }
        let start = model.firstface as usize;
        let count = model.numfaces as usize;
        let Some(end) = start.checked_add(count) else {
            report.invalid_references += 1;
            report.issues.push(AssetIssue {
                face_index: None,
                code: "invalid_model_range".to_string(),
                message: format!("模型 {model_index} 面区间溢出"),
            });
            continue;
        };
        if start > faces.len() || end > faces.len() {
            report.invalid_references += 1;
            report.issues.push(AssetIssue {
                face_index: None,
                code: "invalid_model_range".to_string(),
                message: format!("模型 {model_index} 面区间越界：{start}..{end} / {}", faces.len()),
            });
            continue;
        }
        for face in start..end {
            if face_owner[face] != usize::MAX {
                return Err(AssetError::format(format!(
                    "模型 {model_index} 面区间 {start}..{end} 与模型 {} 在源面 {face} 重复覆盖",
                    face_owner[face]
                )));
            }
            face_owner[face] = model_index;
        }
    }

    let mut buckets: Vec<Vec<MeshVertex>> = Vec::new();
    let mut bucket_faces: Vec<Vec<usize>> = Vec::new();
    let mut bucket_atlases: Vec<LightAtlas> = Vec::new();
        let mut bucket_meta: Vec<(usize, String, Option<usize>, MaterialKind, f32)> = Vec::new();
    let mut bucket_index: HashMap<BucketKey, usize> = HashMap::new();
    let mut tex_index: HashMap<String, usize> = HashMap::new();
    let mut map_textures: Vec<MapTexture> = Vec::new();

    for (face_index, face) in faces.iter().enumerate() {
        let source_model = face_owner[face_index];
        let mut entity_class = "worldspawn".to_string();
        let mut material_override: Option<(MaterialKind, f32)> = None;
        if source_model == usize::MAX {
            report.excluded_faces += 1;
            report.issues.push(issue(
                face_index,
                "orphan_face",
                "源面不属于任何 BSP 模型",
            ));
            continue;
        } else if source_model > 0 {
            let Some(entity) = entity_by_model.get(&source_model) else {
                report.excluded_faces += 1;
                report.issues.push(issue(
                    face_index,
                    "unowned_model_face",
                    format!("模型 {source_model} 没有对应刷子实体"),
                ));
                continue;
            };
            entity_class = entity.classname.clone();
            let raw_render_mode = entity.properties.get("rendermode").map(|value| value.trim());
            let render_mode = match raw_render_mode {
                None => 0,
                Some(value) => match value.parse::<i32>() {
                    Ok(mode) => mode,
                    Err(_) => {
                        report.unsupported_features += 1;
                        report.issues.push(issue(
                            face_index,
                            "unknown_render_mode",
                            format!("实体 rendermode 不是整数：{value}"),
                        ));
                        continue;
                    }
                },
            };
            let amount = entity
                .properties
                .get("renderamt")
                .and_then(|value| value.trim().parse::<f32>().ok())
                .unwrap_or(255.0)
                .clamp(0.0, 255.0);
            match render_mode {
                0 => {}
                2 | 4 => {
                    // GoldSrc 2 (texture) 与 4 (solid) 均按 renderamt 做半透明混合；
                    // 保留独立材质状态，避免同纹理普通面与透明面被合批丢失。
                    material_override = Some((MaterialKind::Alpha, amount / 255.0));
                }
                5 => material_override = Some((MaterialKind::Additive, amount / 255.0)),
                other => {
                    report.unsupported_features += 1;
                    report.issues.push(issue(
                        face_index,
                        "unsupported_render_mode",
                        format!("实体 rendermode={other} 尚未支持，不默认降为不透明"),
                    ));
                    continue;
                }
            }
            // 普通刷子实体（func_wall、func_door 等）仍是地图建筑本体的一部分，
            // 保留为独立模型对象并继续按贴图判定 Opaque/Masked，不能当世界灰模丢弃。
        }
        if face.numedges < 3 || face.numedges as usize > 4096 {
            report.invalid_references += 1;
            report.issues.push(issue(
                face_index,
                "degenerate_face",
                "面少于 3 条边或边数异常",
            ));
            continue;
        }
        let Some(ti) = texinfos.get(face.texinfo as usize) else {
            report.invalid_references += 1;
            report
                .issues
                .push(issue(face_index, "invalid_texinfo", "texinfo 下标越界"));
            continue;
        };
        let Some(plane) = planes.get(face.planenum as usize) else {
            report.invalid_references += 1;
            report
                .issues
                .push(issue(face_index, "invalid_plane", "plane 下标越界"));
            continue;
        };
        if ti.miptex < 0 {
            report.excluded_faces += 1;
            report
                .issues
                .push(issue(face_index, "no_texture", "面没有贴图索引"));
            continue;
        }
        let Some(tex_name) = tex_names.get(ti.miptex as usize).cloned() else {
            report.invalid_references += 1;
            report
                .issues
                .push(issue(face_index, "invalid_miptex", "miptex 下标越界"));
            continue;
        };
        // 每个桶保留真实 BSP 模型来源。合批只能在同一来源与材质内进行，
        // 不得把普通刷子实体改写为 worldspawn(0) 而丢失可回查的模型身份。
        let object_model = source_model;
        if is_sky_texture(&tex_name) && material_override.is_none() {
            let face_vertices = match collect_face_vertices(*face, *ti, &vertices_gs, &edges, &surfedges) {
                Ok(v) => v,
                Err(message) => {
                    report.invalid_references += 1;
                    report
                        .issues
                        .push(issue(face_index, "invalid_face_reference", message));
                    continue;
                }
            };
            if face_vertices.len() < 3 {
                report.invalid_references += 1;
                report
                    .issues
                    .push(issue(face_index, "degenerate_face", "有效顶点少于 3"));
                continue;
            }
            let key = BucketKey {
                texture: None,
                material: MaterialKind::Sky,
                opacity: u32::MAX,
                source_model: object_model,
            };
            let bucket = bucket_slot(
                key,
                (object_model, entity_class.clone(), None, MaterialKind::Sky, 1.0),
                &mut bucket_index,
                &mut bucket_meta,
                &mut buckets,
                &mut bucket_faces,
                &mut bucket_atlases,
            );
            let normal = face_normal(*plane, face.side != 0);
            for i in 1..face_vertices.len() - 1 {
                for v in [&face_vertices[0], &face_vertices[i], &face_vertices[i + 1]] {
                    buckets[bucket].push(MeshVertex {
                        position: v.pos.to_array(),
                        normal: normal.to_array(),
                        uv: [v.coord.s / 64.0, 1.0 - v.coord.t / 64.0],
                        lightmap_uv: [0.5, 0.5],
                        color: [1.0, 1.0, 1.0],
                    });
                }
            }
            report.accepted_faces += 1;
            report.sky_faces += 1;
            bucket_faces[bucket].push(face_index);
            continue;
        }
        if tex_name.is_empty() || is_tool_texture(&tex_name) {
            report.excluded_faces += 1;
            report.issues.push(issue(
                face_index,
                "excluded_texture",
                format!("工具/不可见纹理 {tex_name}"),
            ));
            continue;
        }
        if tex_name.starts_with('*') {
            report.unsupported_features += 1;
            report.issues.push(issue(
                face_index,
                "liquid_texture",
                format!("液体纹理 {tex_name} 尚未接入"),
            ));
            continue;
        }
        let Some(wad_tex) = wads.get(&tex_name).cloned() else {
            report.missing_resources += 1;
            report.issues.push(issue(
                face_index,
                "missing_wad_texture",
                format!("WAD 缺少纹理 {tex_name}"),
            ));
            continue;
        };
        let tex_i = *tex_index.entry(wad_tex.name.clone()).or_insert_with(|| {
            let idx = map_textures.len();
            map_textures.push(MapTexture {
                name: wad_tex.name.clone(),
                width: wad_tex.width,
                height: wad_tex.height,
                rgba: Arc::from(wad_tex.rgba.clone()),
                kind: wad_tex.kind,
                source_wad: wad_tex.source_wad.clone(),
            });
            idx
        });
        let (material, opacity) = material_override.unwrap_or((
            if wad_tex.kind == TextureKind::Masked {
                MaterialKind::Masked
            } else {
                MaterialKind::Opaque
            },
            1.0,
        ));
        let key = BucketKey {
            texture: Some(wad_tex.name.clone()),
            material,
            opacity: (opacity * 255.0).round() as u32,
            source_model: object_model,
        };
        let bucket = bucket_slot(
            key,
            (object_model, entity_class.clone(), Some(tex_i), material, opacity),
            &mut bucket_index,
            &mut bucket_meta,
            &mut buckets,
            &mut bucket_faces,
            &mut bucket_atlases,
        );

        let mut face_vertices = match collect_face_vertices(
            *face,
            *ti,
            &vertices_gs,
            &edges,
            &surfedges,
        ) {
            Ok(v) => v,
            Err(message) => {
                report.invalid_references += 1;
                report
                    .issues
                    .push(issue(face_index, "invalid_face_reference", message));
                continue;
            }
        };
        if face_vertices.len() < 3 {
            report.invalid_references += 1;
            report
                .issues
                .push(issue(face_index, "degenerate_face", "有效顶点少于 3"));
            continue;
        }

        let light = sample_face_light(*face, &lighting, &face_vertices, &wad_tex);
        let atlas_bounds = light
            .bounds
            .as_ref()
            .filter(|bounds| bounds.width > 0 && bounds.width as u32 <= LIGHT_ATLAS_WIDTH && bounds.height > 0)
            .copied();
        let (rect_w, rect_h, atlas_x, atlas_y) = if let Some(bounds) = atlas_bounds {
            let w = bounds.width as u32;
            let h = bounds.height as u32;
            let (x, y) = bucket_atlases[bucket].alloc(w, h);
            let style_block = (w as usize) * (h as usize) * 3;
            let style_count = light.style_count;
            for (slot, &style) in face.styles[..style_count].iter().enumerate() {
                bucket_atlases[bucket].write_lightmap(
                    style,
                    x,
                    y,
                    w,
                    h,
                    &lighting,
                    face.lightofs as usize + slot * style_block,
                );
            }
            (w, h, x, y)
        } else {
            let (x, y) = bucket_atlases[bucket].alloc(1, 1);
            bucket_atlases[bucket].write_white(0, x, y);
            (1, 1, x, y)
        };
        for vertex in &mut face_vertices {
            let (local_uv, _) = sample_vertex_light(vertex, &light, *face, &lighting);
            let local_uv = if atlas_bounds.is_some() { local_uv } else { [0.5, 0.5] };
            vertex.lightmap_uv = [
                atlas_x as f32 + local_uv[0] * rect_w as f32,
                atlas_y as f32 + local_uv[1] * rect_h as f32,
            ];
        }
        if light.fullbright || atlas_bounds.is_none() {
            report.fullbright_faces += 1;
            report.issues.push(issue(
                face_index,
                "fullbright_fallback",
                "没有可用 Lightmap 或 surface 无光照，显式使用全亮回退",
            ));
        }
        report.accepted_faces += 1;
        if material == MaterialKind::Additive {
            report.additive_faces += 1;
        }
        bucket_faces[bucket].push(face_index);

        let normal = face_normal(*plane, face.side != 0);
        let face_positions: Vec<Vec3> = face_vertices.iter().map(|v| v.pos).collect();
        let face_bounds = bounds_of(&face_positions);
        for i in 1..face_vertices.len() - 1 {
            for v in [&face_vertices[0], &face_vertices[i], &face_vertices[i + 1]] {
                buckets[bucket].push(MeshVertex {
                    position: v.pos.to_array(),
                    normal: normal.to_array(),
                    uv: [
                        v.coord.s / wad_tex.width.max(1) as f32,
                        1.0 - v.coord.t / wad_tex.height.max(1) as f32,
                    ],
                    lightmap_uv: v.lightmap_uv,
                    color: [1.0, 1.0, 1.0],
                });
            }
        }
        let _ = face_bounds;
    }

    for (i, verts) in buckets.iter_mut().enumerate() {
        let atlas = &bucket_atlases[i];
        let aw = atlas.width.max(1) as f32;
        let ah = atlas.height.max(1) as f32;
        for vertex in verts.iter_mut() {
            vertex.lightmap_uv[0] /= aw;
            vertex.lightmap_uv[1] /= ah;
        }
    }

    let mut meshes = Vec::new();
    let mut bounds: Option<Aabb> = None;
    for (i, (verts, meta)) in buckets.into_iter().zip(bucket_meta.into_iter()).enumerate() {
        if verts.is_empty() {
            continue;
        }
        let mut points = Vec::with_capacity(verts.len());
        for v in &verts {
            let p = Vec3::from_array(v.position);
            points.push(p);
            bounds = Some(match bounds {
                Some(a) => a.extend_point(p),
                None => Aabb::from_min_max(p, p),
            });
        }
        let atlas = &bucket_atlases[i];
        let lightmap = if atlas.height > 0 {
            Some(MapLightmap {
                width: atlas.width,
                height: atlas.height,
                rgba: Arc::from(atlas.blend_rgba(0.0)),
            })
        } else {
            None
        };
        let lightmap_animation = if atlas.height > 0 {
            Some(MapLightmapAnimation {
                width: atlas.width,
                height: atlas.height,
                layers: atlas
                    .layers
                    .iter()
                    .map(|(style, rgba)| MapLightmapLayer {
                        style: *style,
                        rgba: Arc::from(rgba.clone()),
                    })
                    .collect(),
            })
        } else {
            None
        };
        let (source_model, entity_class, texture_index, material, opacity) = meta;
        meshes.push(MapMesh {
            source_model,
            entity_class,
            texture_index,
            material,
            opacity,
            vertices: Arc::from(verts),
            lightmap,
            lightmap_animation,
            local_aabb: bounds_of(&points),
            face_indices: bucket_faces[i].clone(),
            revision: 1,
        });
    }
    report.renderable_meshes = meshes.len();

    let bounds = bounds.unwrap_or_else(|| {
        Aabb::from_min_max(Vec3::new(-8.0, 0.0, -8.0), Vec3::new(8.0, 4.0, 8.0))
    });
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("map")
        .to_string();

    let sky_colors = report.sky_name.as_ref().and_then(|sky_name| {
        let layout = resolve_install(install_root_from_map(path)).ok()?;
        load_sky_colors(&layout, sky_name)
    });
    let sky_atlas = report.sky_name.as_ref().and_then(|sky_name| {
        let layout = resolve_install(install_root_from_map(path)).ok()?;
        load_sky_atlas(&layout, sky_name)
    });
    report.sky_atlas_loaded = sky_atlas.is_some();
    if report.sky_name.is_some() && !report.sky_atlas_loaded && report.missing_sky_resources == 0 {
        report.missing_sky_resources += 1;
        report.issues.push(issue(
            usize::MAX,
            "sky_atlas_decode_failed",
            "六向天空贴图存在但解码/装配失败（需要等大正方形未压缩 24/32 位 TGA）".to_string(),
        ));
    }
    if options.strict && !report.is_strictly_valid() {
        return Err(AssetError::strict(format!(
            "map={stem} source={} accepted={} excluded={} missing={} unsupported={} invalid={} meshes={} unclassified={}",
            report.source_faces,
            report.accepted_faces,
            report.excluded_faces,
            report.missing_resources,
            report.unsupported_features,
            report.invalid_references,
            report.renderable_meshes,
            report.unclassified_faces(),
        )));
    }

    Ok(LoadedMap {
        name: stem,
        spawn_eye,
        spawn_yaw_rad,
        bounds,
        textures: map_textures,
        meshes,
        report,
        sky_colors,
        sky_atlas,
    })
}

/// 返回 skyname 缺失的方向文件名（按 ft,bk,lf,rt,up,dn 顺序），供资产校验与诊断共用。
fn missing_sky_directions(layout: &InstallLayout, sky_name: &str) -> Vec<String> {
    let mut missing = Vec::new();
    for suffix in ["ft", "bk", "lf", "rt", "up", "dn"] {
        let file = format!("{}{}.tga", sky_name.to_ascii_lowercase(), suffix);
        let found = layout.cstrike.join("gfx").join("env").join(&file).is_file()
            || layout.valve.join("gfx").join("env").join(&file).is_file();
        if !found {
            missing.push(file);
        }
    }
    missing
}

/// 六向 TGA 与 Sparkle 图集槽位（+X,-X,+Y,-Y,+Z,-Z）的固定对应。
///
/// 产品坐标由 GoldSrc `(x,y,z) -> (x,z,-y)` 得到：
/// `ft(+X GoldSrc)=+X`、`bk=-X`、`up=+Y`、`dn=-Y`、`rt(-Y GoldSrc)=+Z`、`lf(+Y GoldSrc)=-Z`。
/// 六个 TGA 保持统一的底行原点存放顺序，图集槽位内部不做旋转或镜像。
const SKY_SLOT_FILES: [&str; 6] = ["ft", "bk", "up", "dn", "rt", "lf"];

/// 解码 GoldSrc 六向天空 TGA 并求平均色（按 Sparkle 槽位顺序）。
fn load_sky_colors(layout: &InstallLayout, sky_name: &str) -> Option<[[f32; 3]; 6]> {
    let names = SKY_SLOT_FILES;
    let mut colors = [[0.0f32; 3]; 6];
    for (slot, side) in names.iter().enumerate() {
        let file = format!("{}{}.tga", sky_name.to_ascii_lowercase(), side);
        let path = {
            let cstrike = layout.cstrike.join("gfx").join("env").join(&file);
            if cstrike.is_file() {
                cstrike
            } else {
                layout.valve.join("gfx").join("env").join(&file)
            }
        };
        let bytes = fs::read(&path).ok()?;
        colors[slot] = average_tga_rgb(&bytes)?;
    }
    Some(colors)
}

fn load_sky_atlas(layout: &InstallLayout, sky_name: &str) -> Option<(u32, u32, Vec<u8>)> {
    let mut faces = Vec::with_capacity(6);
    for side in SKY_SLOT_FILES {
        let file = format!("{}{}.tga", sky_name.to_ascii_lowercase(), side);
        let cstrike = layout.cstrike.join("gfx").join("env").join(&file);
        let path = if cstrike.is_file() {
            cstrike
        } else {
            layout.valve.join("gfx").join("env").join(&file)
        };
        let bytes = fs::read(&path).ok()?;
        faces.push(decode_tga_rgba(&bytes)?);
    }
    assemble_sky_atlas(&faces)
}

/// 将六个面按 Sparkle 图集槽位（+X,-X,+Y,-Y,+Z,-Z）水平拼成一行。
/// 各面必须为等大正方形，槽位内不改写方向，以便直接由 shader 的六向公式采样。
fn assemble_sky_atlas(faces: &[(u32, u32, Vec<u8>)]) -> Option<(u32, u32, Vec<u8>)> {
    if faces.len() != 6 {
        return None;
    }
    let (face_w, face_h) = (faces[0].0, faces[0].1);
    if face_w == 0 || face_w != face_h {
        return None;
    }
    if faces.iter().any(|(w, h, _)| *w != face_w || *h != face_h) {
        return None;
    }
    let atlas_w = face_w.checked_mul(6)?;
    let mut rgba = Vec::with_capacity(atlas_w as usize * face_h as usize * 4);
    for y in 0..face_h as usize {
        for (_, _, face) in faces {
            let row = &face[y * face_w as usize * 4..(y + 1) * face_w as usize * 4];
            rgba.extend_from_slice(row);
        }
    }
    Some((atlas_w, face_h, rgba))
}

fn decode_tga_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.len() < 18 || bytes[2] != 2 {
        return None;
    }
    let width = u16::from_le_bytes(bytes[12..14].try_into().ok()?) as usize;
    let height = u16::from_le_bytes(bytes[14..16].try_into().ok()?) as usize;
    let bpp = bytes[16] as usize;
    let channels = bpp / 8;
    if width == 0 || height == 0 || !(bpp == 24 || bpp == 32) {
        return None;
    }
    let pixels = width.checked_mul(height)?;
    let end = 18usize.checked_add(pixels.checked_mul(channels)?)?;
    if bytes.len() < end {
        return None;
    }
    // 图集存储统一采用底行优先（row0=图像底边），与 Sparkle sky.hlsl 的
    // `atlas_uv.y = 1 - uv.y` 采样一致。TGA 描述符 bit5 表示文件本身为顶行优先，需要翻转。
    let top_origin = bytes[17] & 0x20 != 0;
    let mut rgba = Vec::with_capacity(pixels * 4);
    for row in 0..height {
        let source_row = if top_origin { height - 1 - row } else { row };
        let start = 18 + source_row * width * channels;
        for pixel in bytes[start..start + width * channels].chunks_exact(channels) {
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], if channels == 4 { pixel[3] } else { 255 }]);
        }
    }
    Some((width as u32, height as u32, rgba))
}

fn average_tga_rgb(bytes: &[u8]) -> Option<[f32; 3]> {
    if bytes.len() < 18 || bytes[2] != 2 {
        return None;
    }
    let width = u16::from_le_bytes(bytes[12..14].try_into().ok()?) as usize;
    let height = u16::from_le_bytes(bytes[14..16].try_into().ok()?) as usize;
    let bpp = bytes[16] as usize;
    let channels = bpp / 8;
    if width == 0 || height == 0 || !(bpp == 24 || bpp == 32) {
        return None;
    }
    let pixels = width.checked_mul(height)?;
    let end = 18usize.checked_add(pixels.checked_mul(channels)?)?;
    if bytes.len() < end {
        return None;
    }
    let mut sum = [0u64; 3];
    for pixel in bytes[18..end].chunks_exact(channels) {
        // TGA 为 BGR(A) 字节序。
        sum[0] += pixel[2] as u64;
        sum[1] += pixel[1] as u64;
        sum[2] += pixel[0] as u64;
    }
    let n = pixels as f32 * 255.0;
    Some([
        (sum[0] as f32 / n).clamp(0.0, 1.0),
        (sum[1] as f32 / n).clamp(0.0, 1.0),
        (sum[2] as f32 / n).clamp(0.0, 1.0),
    ])
}

struct CollectedVertex {
    pos: Vec3,
    coord: TexCoordPx,
    lightmap_uv: [f32; 2],
    /// 保留逐顶点采样的原始值供既有单元测试与回退路径读取；正式渲染使用图集逐像素采样。
    #[allow(dead_code)]
    light_color: [f32; 3],
}

struct LightSample {
    fullbright: bool,
    bounds: Option<LightBounds>,
    style_count: usize,
}

#[derive(Clone, Copy)]
struct LightBounds {
    min_s: i32,
    min_t: i32,
    width: i32,
    height: i32,
}

const LIGHT_ATLAS_WIDTH: u32 = 512;

/// One shelf-packed RGBA atlas for all face lightmaps sharing a WAD texture.
/// Each face occupies its own rectangle; vertices carry atlas texel coordinates.
struct LightAtlas {
    width: u32,
    height: u32,
    cursor_x: u32,
    cursor_y: u32,
    shelf_h: u32,
    /// 按 style 升序保存的原始线性 RGBA 层；未参与的像素为 0。
    layers: Vec<(u8, Vec<u8>)>,
}

impl LightAtlas {
    fn new() -> Self {
        Self {
            width: LIGHT_ATLAS_WIDTH,
            height: 0,
            cursor_x: 0,
            cursor_y: 0,
            shelf_h: 0,
            layers: Vec::new(),
        }
    }

    fn resize_layers(&mut self) {
        let bytes = (self.width * self.height * 4) as usize;
        for (_, rgba) in &mut self.layers {
            rgba.resize(bytes, 0);
        }
    }

    fn layer_mut(&mut self, style: u8) -> &mut Vec<u8> {
        if let Some(pos) = self.layers.iter().position(|(s, _)| *s == style) {
            return &mut self.layers[pos].1;
        }
        let pos = self
            .layers
            .iter()
            .position(|(s, _)| *s > style)
            .unwrap_or(self.layers.len());
        let bytes = (self.width * self.height * 4) as usize;
        self.layers.insert(pos, (style, vec![0; bytes]));
        &mut self.layers[pos].1
    }

    fn alloc(&mut self, w: u32, h: u32) -> (u32, u32) {
        if self.cursor_x + w > self.width {
            self.cursor_x = 0;
            self.cursor_y += self.shelf_h.max(1);
            self.shelf_h = 0;
        }
        let x = self.cursor_x;
        let y = self.cursor_y;
        self.cursor_x += w;
        self.shelf_h = self.shelf_h.max(h);
        let needed_h = self.cursor_y + self.shelf_h;
        if needed_h > self.height {
            self.height = needed_h;
            self.resize_layers();
        }
        (x, y)
    }

    fn write_white(&mut self, style: u8, x: u32, y: u32) {
        let idx = ((y * self.width + x) * 4) as usize;
        let layer = self.layer_mut(style);
        layer[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
    }

    fn write_lightmap(
        &mut self,
        style: u8,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        lighting: &[u8],
        ofs: usize,
    ) {
        let atlas_width = self.width;
        let layer = self.layer_mut(style);
        for row in 0..height {
            for col in 0..width {
                let src = ofs + ((row * width + col) * 3) as usize;
                let dst = (((y + row) * atlas_width + (x + col)) * 4) as usize;
                layer[dst..dst + 4].copy_from_slice(&[
                    lighting[src],
                    lighting[src + 1],
                    lighting[src + 2],
                    255,
                ]);
            }
        }
    }

    fn blend_rgba(&self, time_seconds: f32) -> Vec<u8> {
        let animation = MapLightmapAnimation {
            width: self.width,
            height: self.height,
            layers: self
                .layers
                .iter()
                .map(|(style, rgba)| MapLightmapLayer {
                    style: *style,
                    rgba: Arc::from(rgba.clone()),
                })
                .collect(),
        };
        animation.blend_rgba(time_seconds)
    }
}

fn expose_channel(value: f32) -> f32 {
    const DISPLAY_GAMMA: f32 = 1.8;
    const EXPOSURE: f32 = 1.15;
    (value.clamp(0.0, 1.0).powf(1.0 / DISPLAY_GAMMA) * EXPOSURE).clamp(0.0, 1.0)
}

#[allow(clippy::type_complexity)]
fn bucket_slot(
    key: BucketKey,
    meta: (usize, String, Option<usize>, MaterialKind, f32),
    index: &mut HashMap<BucketKey, usize>,
    meta_list: &mut Vec<(usize, String, Option<usize>, MaterialKind, f32)>,
    buckets: &mut Vec<Vec<MeshVertex>>,
    bucket_faces: &mut Vec<Vec<usize>>,
    bucket_atlases: &mut Vec<LightAtlas>,
) -> usize {
    *index.entry(key).or_insert_with(|| {
        let slot = buckets.len();
        meta_list.push(meta);
        buckets.push(Vec::new());
        bucket_faces.push(Vec::new());
        bucket_atlases.push(LightAtlas::new());
        slot
    })
}

#[allow(clippy::too_many_arguments)]
fn collect_face_vertices(
    face: Face,
    ti: TexInfo,
    vertices_gs: &[[f32; 3]],
    edges: &[[u16; 2]],
    surfedges: &[i32],
) -> Result<Vec<CollectedVertex>, String> {
    let mut out = Vec::with_capacity(face.numedges as usize);
    for e in 0..face.numedges as i32 {
        let se_index = face
            .firstedge
            .checked_add(e)
            .ok_or_else(|| "surfedge 下标溢出".to_string())?;
        let se = *surfedges
            .get(se_index as usize)
            .ok_or_else(|| "surfedge 下标越界".to_string())?;
        let edge_index = se.unsigned_abs() as usize;
        let edge = edges
            .get(edge_index)
            .ok_or_else(|| "edge 下标越界".to_string())?;
        let vi = if se < 0 { edge[1] } else { edge[0] } as usize;
        let gv = *vertices_gs
            .get(vi)
            .ok_or_else(|| "vertex 下标越界".to_string())?;
        let s = ti.s_axis[0] * gv[0] + ti.s_axis[1] * gv[1] + ti.s_axis[2] * gv[2] + ti.s_axis[3];
        let t = ti.t_axis[0] * gv[0] + ti.t_axis[1] * gv[1] + ti.t_axis[2] * gv[2] + ti.t_axis[3];
        out.push(CollectedVertex {
            pos: gs_to_vec(gv),
            coord: TexCoordPx { s, t },
            lightmap_uv: [0.5, 0.5],
            light_color: [1.0, 1.0, 1.0],
        });
    }
    Ok(out)
}

fn sample_face_light(
    face: Face,
    lighting: &[u8],
    verts: &[CollectedVertex],
    _tex: &crate::wad::WadTexture,
) -> LightSample {
    let fullbright = LightSample {
        fullbright: true,
        bounds: None,
        style_count: 0,
    };
    let style_count = face.styles.iter().take_while(|&&s| s != 255).count();
    if face.lightofs < 0 || style_count == 0 || lighting.is_empty() || verts.len() < 3 {
        return fullbright;
    }
    let min_s_px = verts
        .iter()
        .map(|v| v.coord.s)
        .fold(f32::INFINITY, f32::min);
    let max_s_px = verts
        .iter()
        .map(|v| v.coord.s)
        .fold(f32::NEG_INFINITY, f32::max);
    let min_t_px = verts
        .iter()
        .map(|v| v.coord.t)
        .fold(f32::INFINITY, f32::min);
    let max_t_px = verts
        .iter()
        .map(|v| v.coord.t)
        .fold(f32::NEG_INFINITY, f32::max);
    let min_s = (min_s_px / 16.0).floor() as i32;
    let max_s = (max_s_px / 16.0).ceil() as i32;
    let min_t = (min_t_px / 16.0).floor() as i32;
    let max_t = (max_t_px / 16.0).ceil() as i32;
    let width = max_s - min_s + 1;
    let height = max_t - min_t + 1;
    if width <= 0 || height <= 0 || width > 4096 || height > 4096 {
        return fullbright;
    }
    let bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(3));
    let Some(block_bytes) = bytes else {
        return fullbright;
    };
    let total_bytes = match block_bytes.checked_mul(style_count) {
        Some(total) => total,
        None => return fullbright,
    };
    let start = face.lightofs as usize;
    if start
        .checked_add(total_bytes)
        .is_none_or(|end| end > lighting.len())
    {
        return fullbright;
    }
    let bounds = LightBounds {
        min_s,
        min_t,
        width,
        height,
    };
    LightSample {
        fullbright: false,
        bounds: Some(bounds),
        style_count,
    }
}

fn sample_vertex_light(
    vertex: &CollectedVertex,
    light: &LightSample,
    face: Face,
    lighting: &[u8],
) -> ([f32; 2], [f32; 3]) {
    let Some(bounds) = &light.bounds else {
        return ([0.5, 0.5], [1.0, 1.0, 1.0]);
    };
    let lu = (((vertex.coord.s / 16.0).floor() as i32) - bounds.min_s).clamp(0, bounds.width - 1);
    let lv = (((vertex.coord.t / 16.0).floor() as i32) - bounds.min_t).clamp(0, bounds.height - 1);
    let idx = (lv * bounds.width + lu) as usize;
    let start = face.lightofs as usize + idx * 3;
    if start + 3 > lighting.len() {
        return ([0.5, 0.5], [1.0, 1.0, 1.0]);
    }
    // GoldSrc lightmaps use RGB bytes. Convert to linear-ish 0..1; the scene layer applies exposure.
    let color = [
        lighting[start] as f32 / 255.0,
        lighting[start + 1] as f32 / 255.0,
        lighting[start + 2] as f32 / 255.0,
    ];
    let u = (lu as f32 + 0.5) / bounds.width as f32;
    let v = (lv as f32 + 0.5) / bounds.height as f32;
    ([u, v], color)
}

fn issue(face_index: usize, code: &str, message: impl Into<String>) -> AssetIssue {
    AssetIssue {
        face_index: Some(face_index),
        code: code.to_string(),
        message: message.into(),
    }
}

fn bounds_of(points: &[Vec3]) -> Aabb {
    let mut min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for p in points {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        min.z = min.z.min(p.z);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
        max.z = max.z.max(p.z);
    }
    if !min.x.is_finite() || !max.x.is_finite() {
        return Aabb::from_min_max(Vec3::ZERO, Vec3::ZERO);
    }
    Aabb::from_min_max(min, max)
}

fn install_root_from_map(map: &Path) -> &Path {
    map.parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .unwrap_or_else(|| map.parent().unwrap_or(Path::new(".")))
}

fn gs_to_vec(p: [f32; 3]) -> Vec3 {
    Vec3::new(p[0] * UNIT_SCALE, p[2] * UNIT_SCALE, -p[1] * UNIT_SCALE)
}

fn face_normal(plane: [f32; 4], flip: bool) -> Vec3 {
    let mut n = Vec3::new(plane[0], plane[2], -plane[1]);
    if flip {
        n = n.scale(-1.0);
    }
    n.normalized()
}

/// 不参与可视渲染的工具纹理。
fn is_tool_texture(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "clip" | "aaatrigger" | "null" | "origin"
    )
}

fn is_sky_texture(name: &str) -> bool {
    name.eq_ignore_ascii_case("sky")
}

fn parse_lumps(data: &[u8]) -> Result<[Lump; 15], AssetError> {
    let mut lumps = [Lump { ofs: 0, len: 0 }; 15];
    for i in 0..15 {
        let base = 4 + i * 8;
        if base + 8 > data.len() {
            return Err(AssetError::format("BSP lump 表损坏"));
        }
        let ofs = i32::from_le_bytes(data[base..base + 4].try_into().unwrap());
        let len = i32::from_le_bytes(data[base + 4..base + 8].try_into().unwrap());
        if ofs < 0 || len < 0 {
            return Err(AssetError::format("BSP lump 偏移或长度为负"));
        }
        lumps[i] = Lump {
            ofs: ofs as usize,
            len: len as usize,
        };
    }
    Ok(lumps)
}

fn lump_bytes<'a>(data: &'a [u8], lump: Lump) -> Result<&'a [u8], AssetError> {
    if lump
        .ofs
        .checked_add(lump.len)
        .is_none_or(|end| end > data.len())
    {
        return Err(AssetError::format("BSP lump 越界"));
    }
    Ok(&data[lump.ofs..lump.ofs + lump.len])
}

fn lump_str(data: &[u8], lump: Lump) -> Result<String, AssetError> {
    Ok(String::from_utf8_lossy(lump_bytes(data, lump)?).into_owned())
}

fn parse_texture_names(data: &[u8], lump: Lump) -> Result<Vec<String>, AssetError> {
    let bytes = lump_bytes(data, lump)?;
    if bytes.len() < 4 {
        return Ok(Vec::new());
    }
    let count = i32::from_le_bytes(bytes[0..4].try_into().unwrap());
    if count < 0 || count as usize > 1_000_000 {
        return Err(AssetError::format("BSP 纹理数量异常"));
    }
    let count = count as usize;
    let mut names = Vec::with_capacity(count);
    for i in 0..count {
        let o = 4 + i * 4;
        if o + 4 > bytes.len() {
            break;
        }
        let tex_ofs = i32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
        if tex_ofs < 0 {
            names.push(String::new());
            continue;
        }
        let start = tex_ofs as usize;
        if start.checked_add(16).is_none_or(|end| end > bytes.len()) {
            names.push(String::new());
            continue;
        }
        names.push(c_str(&bytes[start..start + 16]).to_string());
    }
    Ok(names)
}

fn parse_planes(data: &[u8], lump: Lump) -> Result<Vec<[f32; 4]>, AssetError> {
    let bytes = lump_bytes(data, lump)?;
    let stride = 20;
    let mut out = Vec::with_capacity(bytes.len() / stride);
    for chunk in bytes.chunks(stride) {
        if chunk.len() < stride {
            break;
        }
        out.push([
            f32::from_le_bytes(chunk[0..4].try_into().unwrap()),
            f32::from_le_bytes(chunk[4..8].try_into().unwrap()),
            f32::from_le_bytes(chunk[8..12].try_into().unwrap()),
            f32::from_le_bytes(chunk[12..16].try_into().unwrap()),
        ]);
    }
    Ok(out)
}

fn parse_vertices(data: &[u8], lump: Lump) -> Result<Vec<[f32; 3]>, AssetError> {
    let bytes = lump_bytes(data, lump)?;
    let mut out = Vec::with_capacity(bytes.len() / 12);
    for chunk in bytes.chunks(12) {
        if chunk.len() < 12 {
            break;
        }
        out.push([
            f32::from_le_bytes(chunk[0..4].try_into().unwrap()),
            f32::from_le_bytes(chunk[4..8].try_into().unwrap()),
            f32::from_le_bytes(chunk[8..12].try_into().unwrap()),
        ]);
    }
    Ok(out)
}

fn parse_texinfos(data: &[u8], lump: Lump) -> Result<Vec<TexInfo>, AssetError> {
    let bytes = lump_bytes(data, lump)?;
    let stride = 40;
    let mut out = Vec::with_capacity(bytes.len() / stride);
    for chunk in bytes.chunks(stride) {
        if chunk.len() < stride {
            break;
        }
        out.push(TexInfo {
            s_axis: [
                f32::from_le_bytes(chunk[0..4].try_into().unwrap()),
                f32::from_le_bytes(chunk[4..8].try_into().unwrap()),
                f32::from_le_bytes(chunk[8..12].try_into().unwrap()),
                f32::from_le_bytes(chunk[12..16].try_into().unwrap()),
            ],
            t_axis: [
                f32::from_le_bytes(chunk[16..20].try_into().unwrap()),
                f32::from_le_bytes(chunk[20..24].try_into().unwrap()),
                f32::from_le_bytes(chunk[24..28].try_into().unwrap()),
                f32::from_le_bytes(chunk[28..32].try_into().unwrap()),
            ],
            miptex: i32::from_le_bytes(chunk[32..36].try_into().unwrap()),
        });
    }
    Ok(out)
}

fn parse_faces(data: &[u8], lump: Lump) -> Result<Vec<Face>, AssetError> {
    let bytes = lump_bytes(data, lump)?;
    let stride = 20;
    let mut out = Vec::with_capacity(bytes.len() / stride);
    for chunk in bytes.chunks(stride) {
        if chunk.len() < stride {
            break;
        }
        out.push(Face {
            planenum: u16::from_le_bytes(chunk[0..2].try_into().unwrap()),
            side: i16::from_le_bytes(chunk[2..4].try_into().unwrap()),
            firstedge: i32::from_le_bytes(chunk[4..8].try_into().unwrap()),
            numedges: i16::from_le_bytes(chunk[8..10].try_into().unwrap()),
            texinfo: i16::from_le_bytes(chunk[10..12].try_into().unwrap()),
            styles: [chunk[12], chunk[13], chunk[14], chunk[15]],
            lightofs: i32::from_le_bytes(chunk[16..20].try_into().unwrap()),
        });
    }
    Ok(out)
}

fn parse_lighting(data: &[u8], lump: Lump) -> Result<Vec<u8>, AssetError> {
    Ok(lump_bytes(data, lump)?.to_vec())
}

fn parse_edges(data: &[u8], lump: Lump) -> Result<Vec<[u16; 2]>, AssetError> {
    let bytes = lump_bytes(data, lump)?;
    let mut out = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 4 {
            break;
        }
        out.push([
            u16::from_le_bytes(chunk[0..2].try_into().unwrap()),
            u16::from_le_bytes(chunk[2..4].try_into().unwrap()),
        ]);
    }
    Ok(out)
}

fn parse_surfedges(data: &[u8], lump: Lump) -> Result<Vec<i32>, AssetError> {
    let bytes = lump_bytes(data, lump)?;
    let mut out = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 4 {
            break;
        }
        out.push(i32::from_le_bytes(chunk.try_into().unwrap()));
    }
    Ok(out)
}

fn parse_models(data: &[u8], lump: Lump) -> Result<Vec<BspModel>, AssetError> {
    let bytes = lump_bytes(data, lump)?;
    // GoldSrc dmodel_t 固定 64 字节：
    // mins/maxs/origin 各 12 字节，headnode[4] 16 字节，visleafs/firstface/numfaces 各 4 字节。
    let stride = 64;
    let mut out = Vec::with_capacity(bytes.len() / stride);
    for chunk in bytes.chunks(stride) {
        if chunk.len() < stride {
            return Err(AssetError::format(format!(
                "BSP models lump 长度 {} 不是 64 的整数倍",
                bytes.len()
            )));
        }
        let f = |o: usize| f32::from_le_bytes(chunk[o..o + 4].try_into().unwrap());
        let i = |o: usize| i32::from_le_bytes(chunk[o..o + 4].try_into().unwrap());
        out.push(BspModel {
            mins: [f(0), f(4), f(8)],
            maxs: [f(12), f(16), f(20)],
            origin: [f(24), f(28), f(32)],
            headnode: [i(36), i(40), i(44), i(48)],
            visleafs: i(52),
            firstface: i(56),
            numfaces: i(60),
        });
    }
    Ok(out)
}

fn parse_entities(entities: &str) -> Vec<MapEntity> {
    let mut out = Vec::new();
    for block in entities.split('{').skip(1) {
        let body = block.split('}').next().unwrap_or(block);
        let mut entity = MapEntity::default();
        for line in body.lines() {
            let parts: Vec<&str> = line.split('"').collect();
            if parts.len() >= 4 {
                let key = parts[1].trim().to_ascii_lowercase();
                let value = parts[3].to_string();
                if key == "classname" {
                    entity.classname = value.to_ascii_lowercase();
                } else {
                    entity.properties.insert(key, value);
                }
            }
        }
        if !entity.classname.is_empty() {
            out.push(entity);
        }
    }
    out
}

fn validate_entity_model_references(entities: &[MapEntity], models: &[BspModel], report: &mut AssetReport) {
    for entity in entities {
        let Some(raw) = entity.properties.get("model") else {
            continue;
        };
        let value = raw.trim();
        if value.is_empty() {
            continue;
        }
        if value.starts_with('*') {
            match value[1..].parse::<usize>() {
                Ok(index) if index > 0 && index < models.len() => {}
                Ok(index) if index >= models.len() => {
                    report.invalid_references += 1;
                    report.issues.push(AssetIssue {
                        face_index: None,
                        code: "invalid_entity_model_reference".to_string(),
                        message: format!(
                            "实体 {} 引用越界 BSP 模型 {value}（models={}）",
                            entity.classname,
                            models.len()
                        ),
                    });
                }
                _ => {
                    report.invalid_references += 1;
                    report.issues.push(AssetIssue {
                        face_index: None,
                        code: "invalid_entity_model_reference".to_string(),
                        message: format!("实体 {} 的 BSP 模型引用无效：{value}", entity.classname),
                    });
                }
            }
        }
    }
}

fn entity_model_map(entities: &[MapEntity]) -> HashMap<usize, MapEntity> {
    let mut out = HashMap::new();
    for entity in entities {
        let Some(model) = entity.properties.get("model") else {
            continue;
        };
        let Some(index) = model.trim().strip_prefix('*') else {
            continue;
        };
        if let Ok(index) = index.parse::<usize>() {
            if index > 0 {
                out.entry(index).or_insert_with(|| entity.clone());
            }
        }
    }
    out
}

fn parse_entity_wads(entities: &str) -> Vec<String> {
    for block in entities.split('{') {
        if !block.contains("\"wad\"") {
            continue;
        }
        for line in block.lines() {
            if line.contains("\"wad\"") {
                if let Some(v) = entity_value(line) {
                    return v
                        .split(';')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                }
            }
        }
    }
    Vec::new()
}

fn parse_spawn_origin(entities: &str) -> Option<[f32; 3]> {
    for block in entities.split('{') {
        if !block.contains("info_player_start") && !block.contains("info_player_deathmatch") {
            continue;
        }
        for line in block.lines() {
            if line.contains("\"origin\"") {
                if let Some(v) = entity_value(line) {
                    let parts: Vec<f32> = v
                        .split_whitespace()
                        .filter_map(|s| s.parse().ok())
                        .collect();
                    if parts.len() >= 3 {
                        return Some([parts[0], parts[1], parts[2]]);
                    }
                }
            }
        }
    }
    None
}

fn parse_spawn_yaw_deg(entities: &str) -> f32 {
    for block in entities.split('{') {
        if !block.contains("info_player_start") && !block.contains("info_player_deathmatch") {
            continue;
        }
        for line in block.lines() {
            if line.contains("\"angles\"") {
                if let Some(v) = entity_value(line) {
                    let parts: Vec<f32> = v
                        .split_whitespace()
                        .filter_map(|s| s.parse().ok())
                        .collect();
                    if parts.len() >= 2 {
                        return parts[1];
                    }
                }
            }
        }
        return 0.0;
    }
    0.0
}

fn entity_value(line: &str) -> Option<String> {
    let parts: Vec<&str> = line.split('"').collect();
    if parts.len() >= 4 {
        return Some(parts[3].to_string());
    }
    None
}

fn c_str(raw: &[u8]) -> &str {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    std::str::from_utf8(&raw[..end]).unwrap_or("")
}

// Ensure palette load is reachable through this module for callers that prefer one import.
pub use crate::palette as palette_access;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c03_out_of_range_and_malformed_entity_model_references_are_invalid() {
        let entity = |classname: &str, model: &str| {
            let mut properties = HashMap::new();
            properties.insert("model".to_string(), model.to_string());
            MapEntity { classname: classname.to_string(), properties }
        };
        let entities = vec![
            entity("func_wall", "*1"),
            entity("func_door", "*2"),
            entity("func_breakable", "*3"),
            entity("func_wall", "*0"),
            entity("func_wall", "*not_a_number"),
            entity("func_wall", ""),
            entity("cycler", "models/props/crate.mdl"),
        ];
        // 只有索引 0..models.len() 可被 BSP 模型回查；越界与畸形 *N 必须显式记录。
        let models: Vec<BspModel> = (0..3)
            .map(|_| BspModel {
                mins: [0.0; 3],
                maxs: [0.0; 3],
                origin: [0.0; 3],
                headnode: [0; 4],
                visleafs: 0,
                firstface: 0,
                numfaces: 0,
            })
            .collect();
        let mut report = AssetReport::default();
        validate_entity_model_references(&entities, &models, &mut report);
        assert_eq!(report.invalid_references, 3);
        assert_eq!(report.issues.len(), 3);
        assert!(report.issues.iter().all(|issue| issue.code == "invalid_entity_model_reference"));
        assert!(report.issues.iter().any(|issue| issue.message.contains("*3")));
        assert!(report.issues.iter().any(|issue| issue.message.contains("*0")));
        assert!(report.issues.iter().any(|issue| issue.message.contains("*not_a_number")));
    }

    fn push_f32(buf: &mut Vec<u8>, v: f32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }

    fn build_minimal_bsp() -> Vec<u8> {
        let mut lumps: Vec<Vec<u8>> = vec![Vec::new(); 15];

        lumps[0] = b"{ \"classname\" \"info_player_start\" \"origin\" \"16 16 16\" }\0".to_vec();

        let mut planes = Vec::new();
        push_f32(&mut planes, 0.0);
        push_f32(&mut planes, 0.0);
        push_f32(&mut planes, 1.0);
        push_f32(&mut planes, 0.0);
        planes.extend_from_slice(&0i32.to_le_bytes());
        lumps[1] = planes;

        let mut textures = Vec::new();
        textures.extend_from_slice(&1i32.to_le_bytes());
        textures.extend_from_slice(&8i32.to_le_bytes());
        let mut miptex = vec![0u8; 40];
        miptex[..7].copy_from_slice(b"missing");
        textures.extend_from_slice(&miptex);
        lumps[2] = textures;

        let mut vertices = Vec::new();
        for p in [[0.0f32, 0.0, 0.0], [32.0, 0.0, 0.0], [0.0, 0.0, 32.0]] {
            for v in p {
                push_f32(&mut vertices, v);
            }
        }
        lumps[3] = vertices;

        let mut texinfos = Vec::new();
        for v in [1.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            push_f32(&mut texinfos, v);
        }
        texinfos.extend_from_slice(&0i32.to_le_bytes());
        texinfos.extend_from_slice(&0i32.to_le_bytes());
        lumps[6] = texinfos;

        let mut face = Vec::new();
        face.extend_from_slice(&0u16.to_le_bytes());
        face.extend_from_slice(&0i16.to_le_bytes());
        face.extend_from_slice(&0i32.to_le_bytes());
        face.extend_from_slice(&3i16.to_le_bytes());
        face.extend_from_slice(&0i16.to_le_bytes());
        face.extend_from_slice(&[0, 255, 255, 255]);
        face.extend_from_slice(&(-1i32).to_le_bytes());
        lumps[7] = face;

        let mut edges = Vec::new();
        for e in [[0u16, 0u16], [0, 1], [1, 2], [2, 0]] {
            edges.extend_from_slice(&e[0].to_le_bytes());
            edges.extend_from_slice(&e[1].to_le_bytes());
        }
        lumps[12] = edges;

        let mut surfedges = Vec::new();
        for se in [1i32, 2, 3] {
            surfedges.extend_from_slice(&se.to_le_bytes());
        }
        lumps[13] = surfedges;

        let mut models = vec![0u8; 64];
        for (i, v) in [0.0f32, 0.0, 0.0, 32.0, 32.0, 32.0].iter().enumerate() {
            models[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        models[56..60].copy_from_slice(&0i32.to_le_bytes());
        models[60..64].copy_from_slice(&1i32.to_le_bytes());
        lumps[14] = models;

        let header_len = 4 + 15 * 8;
        let mut out = vec![0u8; header_len];
        out[0..4].copy_from_slice(&30i32.to_le_bytes());
        for (i, lump) in lumps.iter().enumerate() {
            let ofs = out.len() as i32;
            let len = lump.len() as i32;
            out[4 + i * 8..4 + i * 8 + 4].copy_from_slice(&ofs.to_le_bytes());
            out[4 + i * 8 + 4..4 + i * 8 + 8].copy_from_slice(&len.to_le_bytes());
            out.extend_from_slice(lump);
        }
        out
    }

    fn temp_bsp_path(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("cs-assets-{}-{name}.bsp", std::process::id()));
        std::fs::write(&path, build_minimal_bsp()).unwrap();
        path
    }

    #[test]
    fn uv_is_not_wrapped_at_vertices() {
        let ti = TexInfo {
            s_axis: [32.0, 0.0, 0.0, 0.0],
            t_axis: [0.0, 0.0, 32.0, 0.0],
            miptex: 0,
        };
        let tex = crate::wad::WadTexture {
            name: "grid".to_string(),
            width: 32,
            height: 32,
            rgba: Vec::new(),
            kind: TextureKind::Opaque,
            source_wad: PathBuf::from("test.wad"),
        };
        let verts_gs = [[0.0, 0.0, 0.0], [32.0, 0.0, 0.0], [32.0, 0.0, 32.0]];
        let edges = [[0, 1], [1, 2], [2, 0]];
        let surfedges = [0, 1, 2];
        let face = Face {
            planenum: 0,
            side: 0,
            firstedge: 0,
            numedges: 3,
            texinfo: 0,
            styles: [0, 255, 255, 255],
            lightofs: -1,
        };
        let verts = collect_face_vertices(face, ti, &verts_gs, &edges, &surfedges).unwrap();
        let light = sample_face_light(face, &[], &verts, &tex);
        assert!(light.fullbright);
        // Raw UVs: s goes 0..1024 and width is 32, so u is 32 (not wrapped back to 0).
        assert!((verts[1].coord.s / tex.width as f32 - 32.0).abs() < 1e-6);
        assert_eq!(verts[0].light_color, [1.0, 1.0, 1.0]);
    }

    #[test]
    fn missing_texture_is_reported_and_strict_mode_rejects_it() {
        let path = temp_bsp_path("missing");
        let mut wads = WadBundle::default();
        let map = load_bsp(&path, &mut wads, &[], LoadOptions { strict: false }).unwrap();
        assert_eq!(map.report.source_faces, 1);
        assert_eq!(map.report.missing_resources, 1);
        assert_eq!(map.report.unclassified_faces(), 0);
        assert_eq!(map.report.renderable_meshes, 0);
        assert!(!map.report.is_strictly_valid());
        let strict = load_bsp(&path, &mut wads, &[], LoadOptions { strict: true });
        assert!(matches!(strict, Err(AssetError::Strict(_))));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn g02_face_normal_respects_plane_and_side_flip() {
        let front = face_normal([0.0, 0.0, 1.0, 0.0], false);
        let back = face_normal([0.0, 0.0, 1.0, 0.0], true);
        // GoldSrc 平面法线 (x, y, z) 映射到产品坐标 (x, z, -y)。
        assert_eq!(front.to_array(), [0.0, 1.0, 0.0], "front normal {front:?}");
        assert_eq!(back.to_array(), [0.0, -1.0, 0.0], "back normal {back:?}");
        assert_ne!(
            front, back,
            "failure counterexample: a back face must not share front normal"
        );
    }

    #[test]
    fn g06_lightmap_samples_distinct_texels_and_not_fullbright() {
        let face = Face {
            planenum: 0,
            side: 0,
            firstedge: 0,
            numedges: 3,
            texinfo: 0,
            styles: [0, 255, 255, 255],
            lightofs: 0,
        };
        let verts = vec![
            CollectedVertex {
                pos: Vec3::ZERO,
                coord: TexCoordPx { s: 0.0, t: 0.0 },
                lightmap_uv: [0.5, 0.5],
                light_color: [1.0; 3],
            },
            CollectedVertex {
                pos: Vec3::ZERO,
                coord: TexCoordPx { s: 16.0, t: 0.0 },
                lightmap_uv: [0.5, 0.5],
                light_color: [1.0; 3],
            },
            CollectedVertex {
                pos: Vec3::ZERO,
                coord: TexCoordPx { s: 0.0, t: 0.0 },
                lightmap_uv: [0.5, 0.5],
                light_color: [1.0; 3],
            },
        ];
        let lighting = [255u8, 0, 0, 0, 255, 0];
        let tex = crate::wad::WadTexture {
            name: "lit".to_string(),
            width: 16,
            height: 16,
            rgba: Vec::new(),
            kind: TextureKind::Opaque,
            source_wad: PathBuf::from("test.wad"),
        };
        let light = sample_face_light(face, &lighting, &verts, &tex);
        assert!(
            !light.fullbright,
            "valid lightmap must not fall back to fullbright"
        );
        let (uv0, c0) = sample_vertex_light(&verts[0], &light, face, &lighting);
        let (uv1, c1) = sample_vertex_light(&verts[1], &light, face, &lighting);
        assert_eq!(c0, [1.0, 0.0, 0.0]);
        assert_eq!(c1, [0.0, 1.0, 0.0]);
        assert_ne!(
            c0, c1,
            "failure counterexample: distinct light texels must differ"
        );
        assert!(uv0[0] > 0.0 && uv1[0] > 0.0 && uv1[1] == 0.5);
    }

    #[test]
    fn multi_style_lightmap_layers_parse_blocks_and_blend_by_style() {
        let face = Face {
            planenum: 0,
            side: 0,
            firstedge: 0,
            numedges: 3,
            texinfo: 0,
            styles: [0, 1, 255, 255],
            lightofs: 0,
        };
        // 1x1 面：全部顶点落在同一个 16px 网格内，style 0 为红，style 1 为蓝；
        // 两段必须连续存储在 lightofs 后。
        let verts = vec![
            CollectedVertex {
                pos: Vec3::ZERO,
                coord: TexCoordPx { s: 0.0, t: 0.0 },
                lightmap_uv: [0.5, 0.5],
                light_color: [1.0; 3],
            },
            CollectedVertex {
                pos: Vec3::ZERO,
                coord: TexCoordPx { s: 0.0, t: 0.0 },
                lightmap_uv: [0.5, 0.5],
                light_color: [1.0; 3],
            },
            CollectedVertex {
                pos: Vec3::ZERO,
                coord: TexCoordPx { s: 0.0, t: 0.0 },
                lightmap_uv: [0.5, 0.5],
                light_color: [1.0; 3],
            },
        ];
        let lighting = [255u8, 0, 0, 0, 0, 255];
        let tex = crate::wad::WadTexture {
            name: "lit".to_string(),
            width: 16,
            height: 16,
            rgba: Vec::new(),
            kind: TextureKind::Opaque,
            source_wad: PathBuf::from("test.wad"),
        };
        let light = sample_face_light(face, &lighting, &verts, &tex);
        assert!(!light.fullbright);
        assert_eq!(light.style_count, 2);
        let mut atlas = LightAtlas::new();
        let (x, y) = atlas.alloc(1, 1);
        for (slot, style) in [0u8, 1].into_iter().enumerate() {
            atlas.write_lightmap(
                style,
                x,
                y,
                1,
                1,
                &lighting,
                slot * 3,
            );
        }
        assert_eq!(atlas.layers.len(), 2);
        assert_eq!(atlas.layers[0].0, 0);
        assert_eq!(atlas.layers[0].1[0..3], [255, 0, 0]);
        assert_eq!(atlas.layers[1].0, 1);
        assert_eq!(atlas.layers[1].1[0..3], [0, 0, 255]);
        // style 1 第二拍 'n' 比 'm' 更亮；style 2 慢脉冲首字符 'a' 全灭、1.2 秒回到 'm'。
        assert_eq!(light_style_intensity(0, 5.0), 1.0);
        assert!((light_style_intensity(1, 0.0) - 1.0).abs() < 1e-6);
        assert!(light_style_intensity(1, 0.2) > light_style_intensity(1, 0.0));
        assert_eq!(light_style_intensity(2, 0.0), 0.0);
        assert!((light_style_intensity(2, 1.2) - 1.0).abs() < 1e-6);
        let at_zero = atlas.blend_rgba(0.0);
        assert_eq!(at_zero[0], 255, "red style 0 stays lit");
        assert_eq!(at_zero[2], 255, "blue flicker style 1 is lit at char 'm'");
        let animated = MapLightmapAnimation {
            width: 1,
            height: 1,
            layers: vec![MapLightmapLayer {
                style: 2,
                rgba: Arc::from(vec![0u8, 0, 128, 255]),
            }],
        };
        assert_eq!(animated.blend_rgba(0.0), [0, 0, 0, 255]);
        assert!(animated.blend_rgba(1.2)[2] > 0);
        // 截断第二段数据必须整面回退全亮，不能越界读取相邻面。
        let truncated = sample_face_light(face, &lighting[..4], &verts, &tex);
        assert!(truncated.fullbright);
    }

    #[test]
    fn strict_empty_scene_cannot_report_renderable_success() {
        let path = temp_bsp_path("empty");
        let mut wads = WadBundle::default();
        let map = load_bsp(&path, &mut wads, &[], LoadOptions { strict: false }).unwrap();
        assert_eq!(map.report.renderable_meshes, 0);
        assert_eq!(map.report.unclassified_faces(), 0);
        assert!(!map.report.is_strictly_valid());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn sky_tga_decoder_reads_bgr_pixels_and_rejects_truncated_or_wrong_type() {
        let mut tga = vec![0u8; 18];
        tga[2] = 2;
        tga[12..14].copy_from_slice(&2u16.to_le_bytes());
        tga[14..16].copy_from_slice(&1u16.to_le_bytes());
        tga[16] = 24;
        tga.extend_from_slice(&[10, 20, 30, 40, 50, 60]); // BGR, BGR
        let (w, h, rgba) = decode_tga_rgba(&tga).expect("24-bit tga decodes");
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgba, vec![30, 20, 10, 255, 60, 50, 40, 255]);
        let avg = average_tga_rgb(&tga).unwrap();
        assert!((avg[0] - 45.0 / 255.0).abs() < 1e-5);
        assert!((avg[1] - 35.0 / 255.0).abs() < 1e-5);
        assert!((avg[2] - 25.0 / 255.0).abs() < 1e-5);
        assert!(decode_tga_rgba(&tga[..20]).is_none(), "truncated pixel data must fail");
        tga[2] = 10;
        assert!(decode_tga_rgba(&tga).is_none(), "unsupported TGA type must fail explicitly");
    }

    #[test]
    fn sky_atlas_requires_all_six_directions_and_reports_missing_name() {
        let root = std::env::temp_dir().join(format!("cs-sky-{}-{}", std::process::id(), std::thread::current().name().unwrap_or("t").replace("::", "_")));
        let _ = std::fs::remove_dir_all(&root);
        let cstrike = root.join("cstrike");
        let valve = root.join("valve");
        let env = cstrike.join("gfx").join("env");
        std::fs::create_dir_all(&env).unwrap();
        std::fs::create_dir_all(&valve).unwrap();
        let layout = InstallLayout {
            root: root.clone(),
            valve: valve.clone(),
            cstrike: cstrike.clone(),
            palette: valve.join("gfx").join("palette.lmp"),
        };
        let mut tga = vec![0u8; 18];
        tga[2] = 2;
        tga[12..14].copy_from_slice(&2u16.to_le_bytes());
        tga[14..16].copy_from_slice(&2u16.to_le_bytes());
        tga[16] = 24;
        tga.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        for side in ["ft", "bk", "lf", "rt", "up"] {
            std::fs::write(env.join(format!("test{side}.tga")), &tga).unwrap();
        }
        assert_eq!(missing_sky_directions(&layout, "test"), vec!["testdn.tga".to_string()]);
        assert!(load_sky_atlas(&layout, "test").is_none(), "missing one face must not upload a partial atlas");
        assert!(load_sky_colors(&layout, "test").is_none(), "missing one face must not fabricate average colors");
        std::fs::write(env.join("testdn.tga"), &tga).unwrap();
        assert!(missing_sky_directions(&layout, "test").is_empty());
        let (w, h, rgba) = load_sky_atlas(&layout, "test").expect("all six square faces form atlas");
        assert_eq!((w, h), (12, 2));
        assert_eq!(rgba.len(), 12 * 2 * 4);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod sky_atlas_tests {
    use super::*;

    #[test]
    fn atlas_slots_follow_sparkle_axis_order_and_preserve_face_content() {
        let faces: Vec<(u32, u32, Vec<u8>)> = (0..6u8)
            .map(|slot| {
                (
                    2,
                    2,
                    vec![
                        slot * 10 + 1, 0, 0, 255, slot * 10 + 2, 0, 0, 255,
                        slot * 10 + 3, 0, 0, 255, slot * 10 + 4, 0, 0, 255,
                    ],
                )
            })
            .collect();
        let (w, h, rgba) = assemble_sky_atlas(&faces).expect("six equal square faces");
        assert_eq!((w, h), (12, 2));
        for slot in 0..6usize {
            let px = (slot * 2) * 4;
            assert_eq!(rgba[px], (slot as u8) * 10 + 1, "slot {slot}");
        }
        assert!(assemble_sky_atlas(&faces[..5]).is_none(), "must require exactly six faces");
        let mut non_square = faces.clone();
        non_square[0] = (2, 1, vec![0; 8]);
        assert!(assemble_sky_atlas(&non_square).is_none(), "must reject non-square sky faces");
    }

    #[test]
    fn tga_bottom_and_top_origin_both_normalize_to_bottom_row_first() {
        let make = |descriptor: u8, row0: [u8; 3], row1: [u8; 3]| {
            let mut bytes = vec![0u8; 18];
            bytes[2] = 2;
            bytes[12..14].copy_from_slice(&1u16.to_le_bytes());
            bytes[14..16].copy_from_slice(&2u16.to_le_bytes());
            bytes[16] = 24;
            bytes[17] = descriptor;
            // BGR byte order
            bytes.extend_from_slice(&[row0[2], row0[1], row0[0]]);
            bytes.extend_from_slice(&[row1[2], row1[1], row1[0]]);
            bytes
        };
        // descriptor 0: row0 is bottom (blue), row1 is top (red)
        let bottom = decode_tga_rgba(&make(0, [0, 0, 255], [255, 0, 0])).expect("bottom-origin");
        assert_eq!(&bottom.2[0..4], &[0, 0, 255, 255]);
        assert_eq!(&bottom.2[4..8], &[255, 0, 0, 255]);
        // descriptor 0x20: row0 is top (red), row1 is bottom (blue); normalized output still bottom first
        let top = decode_tga_rgba(&make(0x20, [255, 0, 0], [0, 0, 255])).expect("top-origin");
        assert_eq!(&top.2[0..4], &[0, 0, 255, 255]);
        assert_eq!(&top.2[4..8], &[255, 0, 0, 255]);
    }

    #[test]
    fn goldsrc_sky_slots_map_to_expected_world_axes() {
        assert_eq!(SKY_SLOT_FILES, ["ft", "bk", "up", "dn", "rt", "lf"]);
    }
}