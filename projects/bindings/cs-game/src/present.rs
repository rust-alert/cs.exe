//! Scene -> Sparkle 正式三维场景适配，以及真实 DX12 截图写入。
//!
//! 该模块不实现渲染器：几何、UV、纹理与光照来自 `cs_scene`，绘制由
//! `sparkle-renderer` 的 `Dx12Scene3dRenderer` 完成。

use std::path::Path;

use cs_scene::{Scene, Transform};
use cs_types::{MaterialKind, MeshVertex, TextureKind, Vec3};
use sparkle_renderer::scene3d::{
    Dx12Scene3dRenderer, Scene3d, Scene3dBlend, Scene3dFrame, Scene3dGeometry, Scene3dInstance, Scene3dMaterial,
    Scene3dRenderer, Scene3dSky, Scene3dTexture, Scene3dView, write_rgba_png,
};

pub const DEFAULT_CAPTURE_WIDTH: u32 = 1280;
pub const DEFAULT_CAPTURE_HEIGHT: u32 = 720;

/// 唯一正式呈现入口：从已提交的 `PresentationSnapshot` 求值 Sparkle 三维场景。
/// 桌面、capture 与 G2 都消费同一快照；光照只传整数 `light_step`。
pub fn scene_from_snapshot(scene: &Scene, snapshot: &cs_runtime::PresentationSnapshot) -> Result<Scene3d, String> {
    if scene.objects.is_empty() {
        return Err("scene has no renderable objects".to_string());
    }
    if snapshot.object_states.len() != scene.objects.len()
        || snapshot.material_revisions.len() != scene.objects.len()
    {
        return Err(format!(
            "presentation snapshot object counts mismatch: states={} materials={} scene={}",
            snapshot.object_states.len(),
            snapshot.material_revisions.len(),
            scene.objects.len()
        ));
    }
    let states = snapshot
        .object_states
        .iter()
        .map(|state| (state.id, state))
        .collect::<std::collections::BTreeMap<_, _>>();
    let materials_by_id = snapshot
        .material_revisions
        .iter()
        .map(|material| (material.object_id, material))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut geometries = Vec::with_capacity(scene.objects.len());
    let mut materials = Vec::with_capacity(scene.objects.len());
    let mut instances = Vec::with_capacity(scene.objects.len());
    let texture_index = scene
        .textures
        .iter()
        .enumerate()
        .map(|(i, t)| (t.asset_id, i))
        .collect::<std::collections::BTreeMap<_, _>>();
    let width = snapshot.viewport.width;
    let height = snapshot.viewport.height;
    if width == 0 || height == 0 {
        return Err("presentation snapshot viewport must be non-zero".to_string());
    }
    for object in &scene.objects {
        let state = states
            .get(&object.id)
            .ok_or_else(|| format!("snapshot missing object state {:016x}", object.id.0))?;
        let material_state = materials_by_id
            .get(&object.id)
            .ok_or_else(|| format!("snapshot missing material revision {:016x}", object.id.0))?;
        if state.render_object_id != object.render_id
            || material_state.render_object_id != object.render_id
            || material_state.material != object.material
            || material_state.opacity.to_bits() != object.opacity.to_bits()
            || material_state.revision != object.revision
            || material_state.texture_asset != object.texture_asset.map(|asset| asset.0)
        {
            return Err(format!(
                "snapshot object/material state does not match scene object {:016x}",
                object.id.0
            ));
        }
        // 天空面是环境背景而非实体内壁：由统一的六方向天空 pass 绘制。
        if !state.visible || object.material == MaterialKind::Sky {
            continue;
        }
        let id = state.render_object_id as u64;
        let positions: Vec<[f32; 3]> = object.vertices.iter().map(|v| v.position).collect();
        let uvs: Vec<[f32; 2]> = object.vertices.iter().map(|v| v.uv).collect();
        let colors: Vec<[f32; 4]> = if object.lightmap.is_some() {
            vec![[1.0, 1.0, 1.0, 1.0]; object.vertices.len()]
        } else {
            object.vertices.iter().map(vertex_light).collect()
        };
        let lightmap_uvs: Vec<[f32; 2]> = object.vertices.iter().map(|v| v.lightmap_uv).collect();
        if positions.is_empty() || positions.len() % 3 != 0 {
            return Err(format!("object {:016x} is not a triangle list", object.id.0));
        }
        let indices: Vec<u32> = (0..positions.len() as u32).collect();
        geometries.push(Scene3dGeometry {
            id,
            positions,
            uvs,
            colors,
            lightmap_uvs,
            indices,
        });
        let opacity = material_state.opacity.clamp(0.0, 1.0);
        let (blend, rgba, texture, lightmap, alpha_cutoff) = match material_state.material {
            MaterialKind::Sky => (Scene3dBlend::Alpha, [0.18, 0.34, 0.56, 1.0], None, None, None),
            MaterialKind::Alpha => {
                let ((width, height, rgba), _) = texture_for(scene, &texture_index, object)?;
                (
                    Scene3dBlend::Alpha,
                    [1.0, 1.0, 1.0, opacity],
                    Some(Scene3dTexture { width, height, rgba }),
                    lightmap_texture_at_step(object, snapshot.light_step),
                    None,
                )
            }
            MaterialKind::Additive => {
                let ((width, height, rgba), _) = texture_for(scene, &texture_index, object)?;
                (
                    Scene3dBlend::Additive,
                    [1.0, 1.0, 1.0, opacity],
                    Some(Scene3dTexture { width, height, rgba }),
                    lightmap_texture_at_step(object, snapshot.light_step),
                    None,
                )
            }
            MaterialKind::Opaque | MaterialKind::Masked => {
                let ((width, height, rgba), kind) = texture_for(scene, &texture_index, object)?;
                (
                    Scene3dBlend::Alpha,
                    [1.0, 1.0, 1.0, 1.0],
                    Some(Scene3dTexture { width, height, rgba }),
                    lightmap_texture_at_step(object, snapshot.light_step),
                    if material_state.material == MaterialKind::Masked || kind == TextureKind::Masked {
                        Some(0.5)
                    } else {
                        None
                    },
                )
            }
        };
        materials.push(Scene3dMaterial {
            id,
            rgba,
            texture,
            lightmap,
            alpha_cutoff,
            blend,
        });
        instances.push(Scene3dInstance {
            object_id: state.render_object_id,
            geometry: id,
            material: id,
            transform: transform_matrix(state.transform),
            visible: state.visible,
        });
    }

    let view = Scene3dView {
        width,
        height,
        clear_color: [0.015, 0.02, 0.03, 1.0],
        view_projection: view_projection_pitched(
            snapshot.camera.eye,
            snapshot.camera.yaw_rad,
            snapshot.camera.pitch_rad,
            width,
            height,
        ),
    };
    Scene3d::new(view, geometries, materials, instances)
        .and_then(|scene3d| {
            let fallback = [
                [0.24, 0.44, 0.72],
                [0.30, 0.50, 0.76],
                [0.08, 0.24, 0.62],
                [0.14, 0.16, 0.18],
                [0.28, 0.48, 0.74],
                [0.22, 0.40, 0.68],
            ];
            let c = scene.sky_colors.unwrap_or(fallback);
            let v = |i: usize| [c[i][0], c[i][1], c[i][2], 1.0];
            scene3d.with_sky(Scene3dSky {
                positive_x: v(0),
                negative_x: v(1),
                positive_y: v(2),
                negative_y: v(3),
                positive_z: v(4),
                negative_z: v(5),
                atlas: scene.sky_atlas.as_ref().map(|(width, height, rgba)| Scene3dTexture {
                    width: *width,
                    height: *height,
                    rgba: rgba.clone(),
                }),
            })
        })
        .map_err(|e| e.to_string())
}

/// 仅更新已驻留场景的视图投影，相机与视口必须来自同一呈现快照。
pub fn update_view_from_snapshot(scene3d: &mut Scene3d, snapshot: &cs_runtime::PresentationSnapshot) {
    scene3d.view.width = snapshot.viewport.width;
    scene3d.view.height = snapshot.viewport.height;
    scene3d.view.view_projection = view_projection_pitched(
        snapshot.camera.eye,
        snapshot.camera.yaw_rad,
        snapshot.camera.pitch_rad,
        snapshot.viewport.width,
        snapshot.viewport.height,
    );
}

/// 只更新带动态 style 的 Lightmap 纹理内容；按整数照明步采样，静态对象和几何保持原位。
pub fn update_lightmaps_at_step(scene3d: &mut Scene3d, scene: &Scene, light_step: u64) -> usize {
    let mut changed = 0usize;
    for object in &scene.objects {
        let Some(animation) = object
            .lightmap_animation
            .as_ref()
            .filter(|animation| animation.has_animated_styles())
        else {
            continue;
        };
        let rgba = animation.blend_rgba_at_step(light_step);
        // 按对象渲染编号查找实例，再按 instance.material 定位已驻留材质。
        let Some(instance) = scene3d
            .instances
            .iter()
            .find(|instance| instance.object_id == object.render_id)
        else {
            continue;
        };
        let material_id = instance.material;
        let Some(material) = scene3d.materials.iter_mut().find(|m| m.id == material_id) else {
            continue;
        };
        let same = material
            .lightmap
            .as_ref()
            .is_some_and(|texture| texture.rgba == rgba);
        if !same {
            material.lightmap = Some(Scene3dTexture {
                width: animation.width,
                height: animation.height,
                rgba,
            });
            changed += 1;
        }
    }
    changed
}
/// 场景是否包含会随时间闪烁/脉冲的 GoldSrc Lightmap style。
pub fn scene_has_animated_lightmaps(scene: &Scene) -> bool {
    scene.objects.iter().any(|object| {
        object
            .lightmap_animation
            .as_ref()
            .is_some_and(|animation| animation.has_animated_styles())
    })
}

fn lightmap_texture_at_step(object: &cs_scene::SceneObject, light_step: u64) -> Option<Scene3dTexture> {
    if let Some(animation) = object.lightmap_animation.as_ref() {
        if animation.has_animated_styles() {
            return Some(Scene3dTexture {
                width: animation.width,
                height: animation.height,
                rgba: animation.blend_rgba_at_step(light_step),
            });
        }
    }
    object.lightmap.as_ref().map(|lightmap| Scene3dTexture {
        width: lightmap.width,
        height: lightmap.height,
        rgba: lightmap.rgba.to_vec(),
    })
}
fn texture_for(
    scene: &Scene,
    index: &std::collections::BTreeMap<cs_scene::AssetId, usize>,
    object: &cs_scene::SceneObject,
) -> Result<((u32, u32, Vec<u8>), TextureKind), String> {
    let Some(asset) = object.texture_asset else {
        return Err(format!("object {:016x} has no texture asset", object.id.0));
    };
    let Some(&i) = index.get(&asset) else {
        return Err(format!(
            "object references missing texture asset {:016x}",
            asset.0
        ));
    };
    let tex = &scene.textures[i];
    Ok(((tex.width, tex.height, tex.rgba.to_vec()), tex.kind))
}

fn vertex_light(vertex: &MeshVertex) -> [f32; 4] {
    let light = expose_light([
        clamp01(vertex.color[0]),
        clamp01(vertex.color[1]),
        clamp01(vertex.color[2]),
    ]);
    [light[0], light[1], light[2], 1.0]
}

/// GoldSrc Lightmap 采样是 0..1 的线性光值，直接输出会明显偏暗；
/// 按显示伽马展开并给少量曝光，再由 Sparkle 顶点色在面上插值。
fn expose_light(light: [f32; 3]) -> [f32; 3] {
    const DISPLAY_GAMMA: f32 = 1.8;
    const EXPOSURE: f32 = 1.15;
    [
        clamp01(light[0].powf(1.0 / DISPLAY_GAMMA) * EXPOSURE),
        clamp01(light[1].powf(1.0 / DISPLAY_GAMMA) * EXPOSURE),
        clamp01(light[2].powf(1.0 / DISPLAY_GAMMA) * EXPOSURE),
    ]
}

fn clamp01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn transform_matrix(t: Transform) -> [[f32; 4]; 4] {
    let (s, c) = t.rotation_y_rad.sin_cos();
    [
        [t.scale[0] * c, 0.0, -t.scale[0] * s, 0.0],
        [0.0, t.scale[1], 0.0, 0.0],
        [t.scale[2] * s, 0.0, t.scale[2] * c, 0.0],
        [t.translation[0], t.translation[1], t.translation[2], 1.0],
    ]
}


fn mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for row in 0..4 {
        for col in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[row][k] * b[k][col];
            }
            out[row][col] = sum;
        }
    }
    out
}

#[cfg(test)]
fn view_projection(eye: Vec3, yaw_rad: f32, width: u32, height: u32) -> [[f32; 4]; 4] {
    view_projection_pitched(eye, yaw_rad, 0.0, width, height)
}

fn view_projection_pitched(
    eye: Vec3,
    yaw_rad: f32,
    pitch_rad: f32,
    width: u32,
    height: u32,
) -> [[f32; 4]; 4] {
    let cp = pitch_rad.cos();
    let forward = Vec3::new(cp * yaw_rad.sin(), pitch_rad.sin(), cp * yaw_rad.cos()).normalized();
    let up_world = Vec3::new(0.0, 1.0, 0.0);
    let right = forward.cross(up_world).normalized();
    let up = right.cross(forward).normalized();
    let view = [
        [right.x, up.x, forward.x, 0.0],
        [right.y, up.y, forward.y, 0.0],
        [right.z, up.z, forward.z, 0.0],
        [-eye.dot(right), -eye.dot(up), -eye.dot(forward), 1.0],
    ];
    let aspect = width.max(1) as f32 / height.max(1) as f32;
    let fov_y = 75.0f32.to_radians();
    let f = 1.0 / (fov_y * 0.5).tan();
    let near = 0.05f32;
    let far = 4096.0f32;
    let projection = [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far / (far - near), 1.0],
        [0.0, 0.0, -near * far / (far - near), 0.0],
    ];
    mul(view, projection)
}

/// 真实 DX12 截图结果；颜色图由调用方决定是否落盘。
pub struct CapturedFrame {
    pub frame: Scene3dFrame,
    pub backend: String,
}

pub fn render_scene(scene: &Scene3d) -> Result<CapturedFrame, String> {
    let mut renderer = Dx12Scene3dRenderer::new()
        .map_err(|e| format!("DX12 GPU 初始化失败（无可用 GPU、驱动过旧或硬件加速被禁用）：{e}"))?;
    render_with(&mut renderer, scene)
}

pub fn render_with(
    renderer: &mut Dx12Scene3dRenderer,
    scene: &Scene3d,
) -> Result<CapturedFrame, String> {
    let backend = renderer.backend_name().to_string();
    let frame = renderer.render(scene).map_err(|e| e.to_string())?;
    Ok(CapturedFrame { frame, backend })
}

/// 写出颜色 PNG、对象 ID 原始 `u32` / 深度原始 `f32` 精确目标，以及供人眼预览的灰度 PNG。
///
/// PNG 预览把对象 ID 截断到低 8 位、把深度量化到 8 位，只用于快速观察；
/// 机器比较必须使用 `*.object-id.u32`（紧致行主序小端 u32）与 `*.depth.f32`（紧致行主序小端 f32）。
pub fn write_capture(out: &Path, captured: &CapturedFrame) -> Result<String, String> {
    let frame = &captured.frame;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
    }
    write_rgba_png(out, frame.width, frame.height, &frame.color).map_err(|e| e.to_string())?;
    let stem = out.with_extension("");
    let id_path = format!("{}.object-id.png", stem.display());
    let mut ids = Vec::with_capacity(frame.object_ids.len() * 4);
    for &id in &frame.object_ids {
        let v = ((id & 0xff) as u8).max(if id == 0 { 0 } else { 1 });
        ids.extend_from_slice(&[v, v, v, 255]);
    }
    write_rgba_png(Path::new(&id_path), frame.width, frame.height, &ids)
        .map_err(|e| format!("write {id_path}: {e}"))?;
    let depth_path = format!("{}.depth.png", stem.display());
    let mut depth = Vec::with_capacity(frame.depth.len() * 4);
    for &d in &frame.depth {
        let v = ((1.0 - d.clamp(0.0, 1.0)) * 255.0).round() as u8;
        depth.extend_from_slice(&[v, v, v, 255]);
    }
    write_rgba_png(Path::new(&depth_path), frame.width, frame.height, &depth)
        .map_err(|e| format!("write {depth_path}: {e}"))?;

    // 原始精度：对象 ID 完整 u32 与深度原始 f32，小端紧致排列。
    let id_raw_path = format!("{}.object-id.u32", stem.display());
    let mut id_raw = Vec::with_capacity(frame.object_ids.len() * 4);
    for id in &frame.object_ids {
        id_raw.extend_from_slice(&id.to_le_bytes());
    }
    std::fs::write(&id_raw_path, &id_raw).map_err(|e| format!("write {id_raw_path}: {e}"))?;
    let depth_raw_path = format!("{}.depth.f32", stem.display());
    let mut depth_raw = Vec::with_capacity(frame.depth.len() * 4);
    for d in &frame.depth {
        depth_raw.extend_from_slice(&d.to_le_bytes());
    }
    std::fs::write(&depth_raw_path, &depth_raw)
        .map_err(|e| format!("write {depth_raw_path}: {e}"))?;

    let visible = frame
        .color
        .chunks_exact(4)
        .filter(|p| p[3] > 0 && (p[0] > 0 || p[1] > 0 || p[2] > 0))
        .count();
    let identified = frame.object_ids.iter().filter(|id| **id != 0).count();
    let min_depth = frame
        .depth
        .iter()
        .copied()
        .filter(|d| d.is_finite())
        .fold(f32::INFINITY, f32::min);
    let max_depth = frame
        .depth
        .iter()
        .copied()
        .filter(|d| d.is_finite())
        .fold(f32::NEG_INFINITY, f32::max);
    let max_id = frame.object_ids.iter().copied().max().unwrap_or(0) as usize;
    let mut counts = vec![0usize; max_id + 1];
    for &id in &frame.object_ids {
        counts[id as usize] += 1;
    }
    let mut histogram = counts
        .iter()
        .enumerate()
        .filter(|(id, count)| *id != 0 && **count > 0)
        .map(|(id, count)| (id, *count))
        .collect::<Vec<_>>();
    histogram.sort_by(|a, b| b.1.cmp(&a.1));
    let top_ids = histogram
        .iter()
        .take(8)
        .map(|(id, count)| format!("{{\"id\":{id},\"pixels\":{count}}}"))
        .collect::<Vec<_>>()
        .join(",");
    Ok(format!(
        "{{\"backend\":\"{}\",\"device\":\"{}\",\"width\":{},\"height\":{},\"submit_seq\":{},\"readback_seq\":{},\"draw_calls\":{},\"instances\":{},\"triangles\":{},\"visible_pixels\":{},\"identified_pixels\":{},\"depth_min\":{:.6},\"depth_max\":{:.6},\"top_object_ids\":[{}],\"color_png\":\"{}\",\"object_id_png\":\"{}\",\"depth_png\":\"{}\",\"object_id_raw\":\"{}\",\"depth_raw\":\"{}\",\"pixels\":{}}}",
        json_escape(&captured.backend),
        json_escape(&frame.device),
        frame.width,
        frame.height,
        frame.submit_seq,
        frame.readback_seq,
        frame.draw_calls,
        frame.instances,
        frame.triangles,
        visible,
        identified,
        if min_depth.is_finite() {
            min_depth
        } else {
            0.0
        },
        if max_depth.is_finite() {
            max_depth
        } else {
            0.0
        },
        top_ids,
        json_escape(&out.display().to_string()),
        json_escape(&id_path),
        json_escape(&depth_path),
        json_escape(&id_raw_path),
        json_escape(&depth_raw_path),
        id_raw.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(m: [[f32; 4]; 4], p: [f32; 3]) -> [f32; 4] {
        let v = [p[0], p[1], p[2], 1.0];
        let mut out = [0.0f32; 4];
        for c in 0..4 {
            for k in 0..4 {
                out[c] += v[k] * m[k][c];
            }
        }
        [out[0] / out[3], out[1] / out[3], out[2] / out[3], out[3]]
    }

    #[test]
    fn view_projection_projects_forward_point_to_screen_center() {
        let eye = Vec3::new(-19.5, -3.48, 47.14);
        let yaw = 3.124;
        let m = view_projection(eye, yaw, 640, 360);
        let ahead = project(m, [eye.x + 0.017, eye.y, eye.z - 10.0]);
        assert!(ahead[0].abs() < 0.05 && ahead[1].abs() < 0.05, "{ahead:?}");
        assert!(ahead[2] > 0.9 && ahead[3] > 9.0, "{ahead:?}");
    }

    #[test]
    fn view_projection_projects_right_point_to_positive_x() {
        let eye = Vec3::new(0.0, 0.0, 0.0);
        let m = view_projection(eye, 0.0, 640, 360);
        let right = project(m, [-1.0, 0.0, 10.0]);
        assert!(right[0] > 0.0, "right vector convention: {right:?}");
    }

    #[test]
    fn exposure_brightens_midtones_and_clamps_highlights() {
        let dark = expose_light([0.2, 0.3, 0.4]);
        assert!(dark[0] > 0.4 && dark[0] < 0.7, "{dark:?}");
        assert!(dark[1] > 0.55 && dark[2] > 0.65, "{dark:?}");
        let bright = expose_light([1.0, 1.0, 1.0]);
        assert_eq!(bright, [1.0, 1.0, 1.0]);
        assert_eq!(expose_light([0.0, f32::NAN, 2.0]), [0.0, 1.0, 1.0]);
    }

    #[test]
    fn raw_capture_preserves_object_ids_beyond_255_and_full_depth_precision() {
        // 反例：8-bit PNG 预览无法区分 256 与 0；原始 u32 必须逐一还原。
        let ids = vec![0u32, 1, 255, 256, 257, 300, 0xDEAD_BEEFu32];
        let depths = vec![1.0f32, 0.0, 0.5, 0.123_456_79, 0.999_999, 0.333_333_34, 0.000_1];
        let width = 7u32;
        let height = 1u32;
        let color = vec![7u8; (width * height * 4) as usize];
        let frame = Scene3dFrame::new(width, height, color, ids.clone(), depths.clone())
            .expect("frame accepts matching target lengths");
        let captured = CapturedFrame {
            frame,
            backend: "test".to_string(),
        };
        let dir = std::env::temp_dir().join(format!(
            "cs-game-raw-capture-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let out = dir.join("frame.png");
        let summary = write_capture(&out, &captured).expect("capture written");
        assert!(summary.contains("object_id_raw"));
        assert!(summary.contains("depth_raw"));

        let raw_ids = std::fs::read(dir.join("frame.object-id.u32")).expect("raw ids file");
        assert_eq!(raw_ids.len(), ids.len() * 4);
        let restored: Vec<u32> = raw_ids
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        assert_eq!(restored, ids, "full u32 object ids must round-trip");

        let raw_depth = std::fs::read(dir.join("frame.depth.f32")).expect("raw depth file");
        assert_eq!(raw_depth.len(), depths.len() * 4);
        let restored_depth: Vec<f32> = raw_depth
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        for (got, want) in restored_depth.iter().zip(depths.iter()) {
            assert_eq!(got.to_bits(), want.to_bits(), "depth must round-trip bit-exactly");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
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
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}
