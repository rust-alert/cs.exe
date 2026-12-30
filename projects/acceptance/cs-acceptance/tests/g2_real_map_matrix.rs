#![cfg(feature = "dx12")]

//! G2 真实画面矩阵：由产品正式会话驱动，在真实地图上拍 3 图 × 6 视角 + 一组连续光照序列。
//!
//! 没有本机安装内容时不伪造通过：打印 `skip:` 并直接返回。
//! 证据目录由 `CS_EVIDENCE_DIR` 指定（写入 `<dir>/g2/`），每帧同时产出原始 `u32` 对象 ID 与
//! `f32` 深度，颜色/预览 PNG 仅作人眼观察。

use std::path::{Path, PathBuf};

use cs_assets::{LoadOptions, discover_install, load_map};
use cs_game::identity::{build_identity_json, sha256_hex};
use cs_game::present::{
    render_with, scene_has_animated_lightmaps, scene_to_scene3d_view_at, update_lightmaps,
    write_capture,
};
use cs_game::session_descriptor;
use cs_runtime::CsRuntime;
use cs_scene::Scene;
use cs_types::Vec3;
use sparkle_harness::Dx12Scene3dRenderer;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const MAPS: [&str; 3] = ["cs_italy", "cs_havana", "cs_747"];

fn content_root() -> Option<PathBuf> {
    let layout = match std::env::var("CS_CONTENT") {
        Ok(v) if !v.trim().is_empty() => discover_install(Some(Path::new(&v))),
        _ => discover_install(None),
    };
    match layout {
        Ok(layout) if layout.root.join("hl.exe").exists() => Some(layout.root),
        _ => None,
    }
}

fn load_scene(root: &Path, map: &str) -> Scene {
    let layout = discover_install(Some(root)).unwrap_or_else(|e| panic!("install {map}: {e}"));
    let loaded = load_map(&layout, map, LoadOptions { strict: true })
        .unwrap_or_else(|e| panic!("load {map}: {e}"));
    Scene::from_map(loaded)
}

fn forward_of(scene: &Scene) -> Vec3 {
    let descriptor = session_descriptor(scene, WIDTH, HEIGHT);
    let runtime = CsRuntime::from_descriptor(descriptor).expect("runtime from descriptor");
    runtime.state().expect("initial state").forward()
}

struct Viewpoint {
    name: &'static str,
    eye: Vec3,
    yaw: f32,
    pitch: f32,
}

fn viewpoints(scene: &Scene) -> Vec<Viewpoint> {
    let forward = forward_of(scene);
    let spawn = Viewpoint {
        name: "v1-spawn",
        eye: scene.spawn_eye,
        yaw: scene.spawn_yaw_rad,
        pitch: 0.0,
    };
    let step = |k: f32| {
        Vec3::new(
            scene.spawn_eye.x + forward.x * k,
            scene.spawn_eye.y + forward.y * k,
            scene.spawn_eye.z + forward.z * k,
        )
    };
    vec![
        Viewpoint {
            name: "v1-spawn",
            eye: scene.spawn_eye,
            yaw: scene.spawn_yaw_rad,
            pitch: 0.0,
        },
        Viewpoint {
            name: "v2-yaw90",
            eye: spawn.eye,
            yaw: spawn.yaw + std::f32::consts::FRAC_PI_2,
            pitch: 0.0,
        },
        Viewpoint {
            name: "v3-look-up",
            eye: spawn.eye,
            yaw: spawn.yaw,
            pitch: 0.85,
        },
        Viewpoint {
            name: "v4-look-down-near",
            eye: step(24.0),
            yaw: spawn.yaw,
            pitch: -0.85,
        },
        Viewpoint {
            name: "v5-moved",
            eye: step(96.0),
            yaw: spawn.yaw,
            pitch: 0.0,
        },
        Viewpoint {
            name: "v6-return-spawn",
            eye: spawn.eye,
            yaw: scene.spawn_yaw_rad,
            pitch: 0.0,
        },
    ]
}

fn viewpoint_descriptor(scene: &Scene, view: &Viewpoint) -> cs_runtime::SessionDescriptor {
    let mut descriptor = session_descriptor(scene, WIDTH, HEIGHT);
    descriptor.spawn_eye = view.eye;
    descriptor.spawn_yaw_rad = view.yaw;
    descriptor.spawn_pitch_rad = view.pitch;
    descriptor
}

fn frame_digest(color: &[u8], ids: &[u32], depth: &[f32]) -> (String, String, String) {
    let id_bytes: Vec<u8> = ids.iter().flat_map(|id| id.to_le_bytes()).collect();
    let depth_bytes: Vec<u8> = depth.iter().flat_map(|d| d.to_le_bytes()).collect();
    (sha256_hex(color), sha256_hex(&id_bytes), sha256_hex(&depth_bytes))
}

#[test]
fn g2_real_map_matrix_drives_product_session_over_three_maps() {
    let Some(root) = content_root() else {
        eprintln!("skip: 未找到本机 Half-Life/CS 安装（CS_CONTENT 或自动发现），不伪造 G2 通过");
        return;
    };
    let evidence = std::env::var("CS_EVIDENCE_DIR").ok().filter(|v| !v.trim().is_empty());
    let out_dir = evidence.map(|dir| PathBuf::from(dir).join("g2"));
    if let Some(dir) = &out_dir {
        std::fs::create_dir_all(dir).expect("create g2 evidence dir");
    }

    let mut matrix_entries: Vec<String> = Vec::new();
    let mut matrix_assertions: Vec<String> = Vec::new();
    for map in MAPS {
        let scene = load_scene(&root, map);
        let views = viewpoints(&scene);

        // 相机只变化时静态几何/基础纹理不应重复上传。
        let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
        let mut baseline_uploads: Option<(u64, u64)> = None;
        let mut spawn_frame: Option<(Vec<u8>, Vec<u32>, Vec<f32>)> = None;

        for view in views.iter() {
            let descriptor = viewpoint_descriptor(&scene, view);
            let mut runtime = CsRuntime::from_descriptor(descriptor).expect("runtime");
            runtime.run_fixed_steps(60).expect("steps");
            let state = runtime.state().expect("state").clone();
            let scene3d = scene_to_scene3d_view_at(
                &scene,
                state.eye(),
                state.yaw_rad,
                state.pitch_rad,
                WIDTH,
                HEIGHT,
                state.light_time_seconds(),
            )
            .expect("scene3d");
            let captured = render_with(&mut renderer, &scene3d).expect("render");
            let stats = renderer.resident_stats().expect("resident stats");
            match &baseline_uploads {
                None => baseline_uploads = Some((stats.geometry_uploads, stats.texture_uploads)),
                Some((geo, tex)) => {
                    assert_eq!(
                        stats.geometry_uploads, *geo,
                        "{map} {}: 仅相机变化不得重新上传几何",
                        view.name
                    );
                    assert_eq!(
                        stats.texture_uploads, *tex,
                        "{map} {}: 仅相机变化不得重新上传纹理",
                        view.name
                    );
                }
            }
            let frame = captured.frame;
            let (c_hash, id_hash, d_hash) =
                frame_digest(&frame.color, &frame.object_ids, &frame.depth);
            let identified = frame.object_ids.iter().filter(|id| **id != 0).count();
            let sky_pixels = frame.width as usize * frame.height as usize - identified;

            if view.name == "v1-spawn" {
                spawn_frame = Some((frame.color.clone(), frame.object_ids.clone(), frame.depth.clone()));
                if map == "cs_italy" {
                    // 天空 pass：清屏像素不得再是清屏色 (4,5,8)，必须是真实天空图集或回退色。
                    let clear_like = frame
                        .color
                        .chunks_exact(4)
                        .zip(frame.object_ids.iter())
                        .filter(|(px, id)| {
                            **id == 0
                                && (px[0] as i32 - 4).abs() <= 1
                                && (px[1] as i32 - 5).abs() <= 1
                                && (px[2] as i32 - 8).abs() <= 1
                        })
                        .count();
                    assert!(
                        sky_pixels > 1000,
                        "Italy 出生视角应可见天空区域，实际 id==0 像素 {sky_pixels}"
                    );
                    assert!(
                        clear_like * 2 < sky_pixels,
                        "Italy 天空不得继续被清屏色替代：clear_like={clear_like}, sky={sky_pixels}"
                    );
                    matrix_assertions.push(format!(
                        "{{\"map\":\"{map}\",\"check\":\"sky_not_clear_color\",\"sky_pixels\":{sky_pixels},\"clear_like\":{clear_like},\"passed\":true}}"
                    ));
                }
            }
            if view.name == "v6-return-spawn" {
                let (c0, ids0, d0) = spawn_frame.as_ref().expect("spawn frame");
                assert_eq!(&frame.object_ids, ids0, "{map} 返回出生视角后对象 ID 必须一致");
                assert_eq!(&frame.depth, d0, "{map} 返回出生视角后深度必须一致");
                let color_mismatch = frame
                    .color
                    .iter()
                    .zip(c0.iter())
                    .filter(|(a, b)| a != b)
                    .count();
                assert_eq!(
                    color_mismatch, 0,
                    "{map} 返回出生视角后颜色必须一致，mismatch bytes={color_mismatch}"
                );
            }
            if let Some(dir) = &out_dir {
                let out = dir.join(format!("{map}-{}.png", view.name));
                let captured2 = cs_game::present::CapturedFrame {
                    frame,
                    backend: captured.backend.clone(),
                };
                let summary = write_capture(&out, &captured2).expect("write capture");
                matrix_entries.push(format!(
                    "{{\"map\":\"{map}\",\"view\":\"{}\",\"step\":{},\"light_time\":{:.6},\"color_sha256\":\"{c_hash}\",\"object_id_sha256\":\"{id_hash}\",\"depth_sha256\":\"{d_hash}\",\"identified_pixels\":{identified},\"sky_pixels\":{sky_pixels},\"capture\":{summary}}}",
                    view.name, state.processed_steps, state.light_time_seconds()
                ));
            } else {
                matrix_entries.push(format!(
                    "{{\"map\":\"{map}\",\"view\":\"{}\",\"step\":{},\"color_sha256\":\"{c_hash}\",\"object_id_sha256\":\"{id_hash}\",\"depth_sha256\":\"{d_hash}\",\"identified_pixels\":{identified},\"sky_pixels\":{sky_pixels}}}",
                    view.name, state.processed_steps
                ));
            }
        }

        // 连续光照序列：选择能看到带标准闪烁样式的画面视角，按模拟时间推进 lightmap，至少应出现一次可见变化。
        if scene_has_animated_lightmaps(&scene) {
            let descriptor = session_descriptor(&scene, WIDTH, HEIGHT);
            let mut runtime = CsRuntime::from_descriptor(descriptor).expect("runtime");
            runtime.run_fixed_steps(1).expect("steps");
            let state = runtime.state().expect("state").clone();
            // 覆盖 0..1.0s：style 10（"aaaaaaaazzzzzzzz"）前 0.8s 为全灭，0.8s 起才点亮。
            let probe_times = [0.0f32, 0.25, 0.5, 0.8, 1.0];
            let mut candidates: Vec<(String, Vec3, f32, f32)> = Vec::new();
            candidates.push((
                "spawn".to_string(),
                state.eye(),
                state.yaw_rad,
                state.pitch_rad,
            ));
            for (index, object) in scene.objects.iter().enumerate() {
                let Some(animation) = object.lightmap_animation.as_ref() else {
                    continue;
                };
                if !animation.has_animated_styles() {
                    continue;
                }
                let c = object.local_aabb.center();
                let t = object.transform.translation;
                let s = object.transform.scale;
                let center = Vec3::new(
                    c.x * s[0] + t[0],
                    c.y * s[1] + t[1],
                    c.z * s[2] + t[2],
                );
                let toward_spawn = state.eye().sub(center);
                let len = toward_spawn.length();
                let dir = if len > 1e-3 {
                    toward_spawn.scale(1.0 / len)
                } else {
                    Vec3::new(0.0, 0.0, 1.0)
                };
                let eye = center.add(dir.scale(64.0));
                let look = center.sub(eye);
                let look_len = look.length().max(1e-3);
                let yaw = look.x.atan2(look.z);
                let pitch = (look.y / look_len).clamp(-1.0, 1.0).asin();
                candidates.push((format!("animated-object-{index}"), eye, yaw, pitch));
                if candidates.len() >= 5 {
                    break;
                }
            }
            let mut chosen: Option<(String, Vec3, f32, f32, Vec<String>)> = None;
            let mut probe_log = Vec::new();
            for (label, eye, yaw, pitch) in &candidates {
                let mut scene3d = scene_to_scene3d_view_at(&scene, *eye, *yaw, *pitch, WIDTH, HEIGHT, 0.0)
                    .expect("scene3d probe");
                let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 probe renderer");
                let mut probe_hashes = Vec::new();
                for t in probe_times {
                    update_lightmaps(&mut scene3d, &scene, t);
                    let captured = render_with(&mut renderer, &scene3d).expect("probe light frame");
                    probe_hashes.push(sha256_hex(&captured.frame.color));
                }
                let distinct_probe = probe_hashes
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len();
                probe_log.push(format!(
                    "{{\"map\":\"{map}\",\"view\":\"{label}\",\"distinct_frames\":{distinct_probe}}}"
                ));
                if distinct_probe >= 2 {
                    chosen = Some((label.clone(), *eye, *yaw, *pitch, probe_hashes));
                    break;
                }
            }
            let Some((label, eye, yaw, pitch, _)) = chosen else {
                panic!("{map} 存在动画 lightmap，但所有候选视角均未观察到可见光照变化: {probe_log:?}");
            };
            let mut scene3d = scene_to_scene3d_view_at(&scene, eye, yaw, pitch, WIDTH, HEIGHT, 0.0)
                .expect("scene3d");
            let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
            let mut hashes = Vec::new();
            let mut changed_ticks = 0usize;
            for tick in 0..6u32 {
                let light_time = tick as f32 * 0.25;
                let changed = update_lightmaps(&mut scene3d, &scene, light_time);
                if changed > 0 {
                    changed_ticks += 1;
                }
                let captured = render_with(&mut renderer, &scene3d).expect("light frame");
                let frame = captured.frame;
                let hash = sha256_hex(&frame.color);
                if let Some(dir) = &out_dir {
                    let out = dir.join(format!("{map}-light-{tick:03}.png"));
                    let captured2 = cs_game::present::CapturedFrame {
                        frame: frame.clone(),
                        backend: captured.backend.clone(),
                    };
                    let _ = write_capture(&out, &captured2).expect("write light capture");
                }
                hashes.push(hash);
            }
            let distinct = hashes
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            assert!(
                distinct >= 2,
                "{map} 连续光照序列应产生可见变化，实际只有 {distinct} 种帧"
            );
            assert!(changed_ticks >= 1, "{map} 连续光照序列至少一个 tick 应更新动态 lightmap");
            matrix_assertions.push(format!(
                "{{\"map\":\"{map}\",\"check\":\"continuous_light_sequence\",\"view\":\"{label}\",\"frames\":6,\"distinct_frames\":{distinct},\"changed_ticks\":{changed_ticks},\"passed\":true}}"
            ));
        } else {
            matrix_assertions.push(format!(
                "{{\"map\":\"{map}\",\"check\":\"continuous_light_sequence\",\"applicable\":false,\"reason\":\"map_has_no_animated_lightmap_styles\"}}"
            ));
        }
    }

    if let Some(dir) = &out_dir {
        let json = format!(
            "{{\"suite\":\"cs.g2.real_map_matrix\",\"build\":{},\"maps\":[\"cs_italy\",\"cs_havana\",\"cs_747\"],\"viewpoints_per_map\":6,\"entries\":[{}],\"assertions\":[{}]}}",
            build_identity_json(),
            matrix_entries.join(","),
            matrix_assertions.join(",")
        );
        std::fs::write(dir.join("matrix.json"), json).expect("write matrix.json");
    }
}
