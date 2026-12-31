#![cfg(feature = "dx12")]

//! G2 真实画面矩阵：每个地图只建立一个正式产品会话，在同一会话内完成
//! 出生、转向、抬头、前移俯视、继续前移、返回出生六个观察条件，并由统一
//! `PresentationSnapshot` 驱动 Sparkle 渲染。另验一组整数照明步的连续光照序列。
//!
//! 没有本机安装内容时不伪造通过：打印 `skip:` 并直接返回。
//! 证据目录由 `CS_EVIDENCE_DIR` 指定（写入 `<dir>/g2/`）。

use std::path::{Path, PathBuf};

use cs_assets::{LoadOptions, discover_install, load_map};
use cs_game::identity::{build_identity_json, sha256_hex};
use cs_game::present::{
    CapturedFrame, render_with, scene_from_snapshot, scene_has_animated_lightmaps, update_lightmaps_at_step,
    write_capture,
};
use cs_game::session_descriptor;
use cs_runtime::{CsRuntime, PresentationSnapshot, KEY_LSHIFT, KEY_R, KEY_W};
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

fn frame_digest(color: &[u8], ids: &[u32], depth: &[f32]) -> (String, String, String) {
    let id_bytes: Vec<u8> = ids.iter().flat_map(|id| id.to_le_bytes()).collect();
    let depth_bytes: Vec<u8> = depth.iter().flat_map(|d| d.to_le_bytes()).collect();
    (sha256_hex(color), sha256_hex(&id_bytes), sha256_hex(&depth_bytes))
}

fn capture_snapshot(
    scene: &Scene,
    runtime: &CsRuntime,
    renderer: &mut Dx12Scene3dRenderer,
) -> (PresentationSnapshot, CapturedFrame) {
    let snapshot = runtime
        .presentation_snapshot(scene)
        .expect("committed presentation snapshot");
    let scene3d = scene_from_snapshot(scene, &snapshot).expect("scene from snapshot");
    let captured = render_with(renderer, &scene3d).expect("render from snapshot");
    (snapshot, captured)
}

fn queue_pointer(runtime: &mut CsRuntime, step: u64, x: f32, y: f32) {
    runtime.queue_pointer(step, x, y).expect("queue pointer");
}

fn queue_key(runtime: &mut CsRuntime, step: u64, code: u32, pressed: bool) {
    runtime.queue_key(step, code, pressed).expect("queue key");
}

struct MatrixContext {
    map: &'static str,
    entries: Vec<String>,
    assertions: Vec<String>,
    out_dir: Option<PathBuf>,
}

impl MatrixContext {
    fn record(
        &mut self,
        view: &str,
        snapshot: &PresentationSnapshot,
        captured: &CapturedFrame,
        identified: usize,
        sky_pixels: usize,
        frame: sparkle_harness::Scene3dFrame,
    ) {
        let (c_hash, id_hash, d_hash) = frame_digest(&frame.color, &frame.object_ids, &frame.depth);
        let snapshot_digest = snapshot.digest();
        if let Some(dir) = &self.out_dir {
            let out = dir.join(format!("{}-{}.png", self.map, view));
            let owned = CapturedFrame {
                frame,
                backend: captured.backend.clone(),
            };
            let summary = write_capture(&out, &owned).expect("write capture");
            self.entries.push(format!(
                "{{\"map\":\"{}\",\"view\":\"{view}\",\"step\":{},\"light_step\":{},\"presentation_digest\":\"{snapshot_digest}\",\"camera\":{{\"eye\":[{:.6},{:.6},{:.6}],\"yaw\":{:.6},\"pitch\":{:.6}}},\"color_sha256\":\"{c_hash}\",\"object_id_sha256\":\"{id_hash}\",\"depth_sha256\":\"{d_hash}\",\"identified_pixels\":{identified},\"sky_pixels\":{sky_pixels},\"presentation\":{},\"capture\":{summary}}}",
                self.map,
                snapshot.committed_step,
                snapshot.light_step,
                snapshot.camera.eye.x,
                snapshot.camera.eye.y,
                snapshot.camera.eye.z,
                snapshot.camera.yaw_rad,
                snapshot.camera.pitch_rad,
                snapshot.json()
            ));
        } else {
            self.entries.push(format!(
                "{{\"map\":\"{}\",\"view\":\"{view}\",\"step\":{},\"light_step\":{},\"presentation_digest\":\"{snapshot_digest}\",\"camera\":{{\"eye\":[{:.6},{:.6},{:.6}],\"yaw\":{:.6},\"pitch\":{:.6}}},\"color_sha256\":\"{c_hash}\",\"object_id_sha256\":\"{id_hash}\",\"depth_sha256\":\"{d_hash}\",\"identified_pixels\":{identified},\"sky_pixels\":{sky_pixels}}}",
                self.map,
                snapshot.committed_step,
                snapshot.light_step,
                snapshot.camera.eye.x,
                snapshot.camera.eye.y,
                snapshot.camera.eye.z,
                snapshot.camera.yaw_rad,
                snapshot.camera.pitch_rad
            ));
        }
    }
}

#[test]
fn g2_real_map_matrix_drives_one_session_over_six_observations_per_map() {
    let Some(root) = content_root() else {
        eprintln!("skip: 未找到本机 Half-Life/CS 安装（CS_CONTENT 或自动发现），不伪造 G2 通过");
        return;
    };
    let evidence = std::env::var("CS_EVIDENCE_DIR").ok().filter(|v| !v.trim().is_empty());
    let out_dir = evidence.map(|dir| PathBuf::from(dir).join("g2"));
    if let Some(dir) = &out_dir {
        std::fs::create_dir_all(dir).expect("create g2 evidence dir");
    }

    let mut all_entries: Vec<String> = Vec::new();
    let mut all_assertions: Vec<String> = Vec::new();
    for map in MAPS {
        let scene = load_scene(&root, map);
        let mut ctx = MatrixContext {
            map,
            entries: Vec::new(),
            assertions: Vec::new(),
            out_dir: out_dir.clone(),
        };

        // 同一会话：初始抓取鼠标，所有移动/旋转/返回都只通过固定步输入推进。
        let mut descriptor = session_descriptor(&scene, WIDTH, HEIGHT);
        descriptor.initial_grab = true;
        let mut runtime = CsRuntime::from_descriptor(descriptor).expect("runtime");
        let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
        let mut baseline_uploads: Option<(u64, u64)> = None;
        let mut spawn_frame: Option<(Vec<u8>, Vec<u32>, Vec<f32>)> = None;
        let mut rendered: Vec<(String, PresentationSnapshot, CapturedFrame)> = Vec::new();

        // step 1: 抓取初始化指针 (0,0)；v1 出生。
        queue_pointer(&mut runtime, 1, 0.0, 0.0);
        runtime.run_fixed_steps(1).expect("step 1");
        let (spawn_snapshot, spawn_capture) = capture_snapshot(&scene, &runtime, &mut renderer);
        assert_eq!(spawn_snapshot.committed_step, 1);
        let spawn_camera = spawn_snapshot.camera.clone();
        spawn_frame = Some((
            spawn_capture.frame.color.clone(),
            spawn_capture.frame.object_ids.clone(),
            spawn_capture.frame.depth.clone(),
        ));
        rendered.push(("v1-spawn".to_string(), spawn_snapshot, spawn_capture));

        // step 2: 指针 +714px -> yaw + 1.5708 rad；v2 转向 90°（同位置同会话）。
        queue_pointer(&mut runtime, 2, 714.0, 0.0);
        runtime.run_fixed_steps(1).expect("step 2");
        let (v2_snapshot, v2_capture) = capture_snapshot(&scene, &runtime, &mut renderer);
        assert_eq!(v2_snapshot.committed_step, 2);
        assert!((v2_snapshot.camera.yaw_rad - scene.spawn_yaw_rad - std::f32::consts::FRAC_PI_2).abs() < 0.01);
        rendered.push(("v2-yaw90".to_string(), v2_snapshot, v2_capture));

        // step 3: R 回出生并保持指针不动；step 4 指针上移 -386px -> pitch +0.8492；v3 抬头。
        queue_key(&mut runtime, 3, KEY_R, true);
        queue_key(&mut runtime, 3, KEY_R, false);
        queue_pointer(&mut runtime, 3, 714.0, 0.0);
        runtime.run_fixed_steps(1).expect("step 3");
        queue_pointer(&mut runtime, 4, 714.0, -386.0);
        runtime.run_fixed_steps(1).expect("step 4");
        let (v3_snapshot, v3_capture) = capture_snapshot(&scene, &runtime, &mut renderer);
        assert_eq!(v3_snapshot.committed_step, 4);
        assert!(v3_snapshot.camera.pitch_rad > 0.8, "v3 pitch {}", v3_snapshot.camera.pitch_rad);
        rendered.push(("v3-look-up".to_string(), v3_snapshot, v3_capture));

        // step 5: R 回出生、保持指针；step 6..17 前进 12 步（Shift 速度 12 -> 2.4 单位）；
        // step 18 松开按键并将指针下移 +386px -> pitch -0.8492；v4 前移后俯视近处。
        queue_key(&mut runtime, 5, KEY_R, true);
        queue_key(&mut runtime, 5, KEY_R, false);
        queue_pointer(&mut runtime, 5, 714.0, -386.0);
        runtime.run_fixed_steps(1).expect("step 5");
        queue_key(&mut runtime, 6, KEY_W, true);
        queue_key(&mut runtime, 6, KEY_LSHIFT, true);
        queue_pointer(&mut runtime, 6, 714.0, -386.0);
        runtime.run_fixed_steps(12).expect("steps 6..17");
        queue_key(&mut runtime, 18, KEY_W, false);
        queue_key(&mut runtime, 18, KEY_LSHIFT, false);
        queue_pointer(&mut runtime, 18, 714.0, 0.0);
        runtime.run_fixed_steps(1).expect("step 18");
        let (v4_snapshot, v4_capture) = capture_snapshot(&scene, &runtime, &mut renderer);
        assert_eq!(v4_snapshot.committed_step, 18);
        assert!(v4_snapshot.camera.pitch_rad < -0.8, "v4 pitch {}", v4_snapshot.camera.pitch_rad);
        rendered.push(("v4-look-down-near".to_string(), v4_snapshot, v4_capture));

        // step 19 R 回出生；step 20..34 前进 15 步（3.0 单位）；step 35 松开；v5 前移后水平视角。
        queue_key(&mut runtime, 19, KEY_R, true);
        queue_key(&mut runtime, 19, KEY_R, false);
        queue_pointer(&mut runtime, 19, 714.0, 0.0);
        runtime.run_fixed_steps(1).expect("step 19");
        queue_key(&mut runtime, 20, KEY_W, true);
        queue_key(&mut runtime, 20, KEY_LSHIFT, true);
        queue_pointer(&mut runtime, 20, 714.0, 0.0);
        runtime.run_fixed_steps(15).expect("steps 20..34");
        queue_key(&mut runtime, 35, KEY_W, false);
        queue_key(&mut runtime, 35, KEY_LSHIFT, false);
        queue_pointer(&mut runtime, 35, 714.0, 0.0);
        runtime.run_fixed_steps(1).expect("step 35");
        let (v5_snapshot, v5_capture) = capture_snapshot(&scene, &runtime, &mut renderer);
        assert_eq!(v5_snapshot.committed_step, 35);
        assert!(
            (v5_snapshot.camera.eye.length() - scene.spawn_eye.length()).abs() > 0.01,
            "v5 must have moved from spawn in the same session"
        );
        rendered.push(("v5-moved".to_string(), v5_snapshot, v5_capture));

        // step 36 R 返回出生；v6 必须与 v1 的三目标一致（相机、光照步数也回到出生状态）。
        queue_key(&mut runtime, 36, KEY_R, true);
        queue_key(&mut runtime, 36, KEY_R, false);
        queue_pointer(&mut runtime, 36, 714.0, 0.0);
        runtime.run_fixed_steps(1).expect("step 36");
        let (v6_snapshot, v6_capture) = capture_snapshot(&scene, &runtime, &mut renderer);
        assert_eq!(v6_snapshot.committed_step, 36);
        assert_eq!(v6_snapshot.camera, spawn_camera, "{map} 合并会话 R 必须回到出生相机");
        rendered.push(("v6-return-spawn".to_string(), v6_snapshot, v6_capture));

        for (name, snapshot, capture) in rendered {
            let frame = &capture.frame;
            let (c_hash, id_hash, d_hash) = frame_digest(&frame.color, &frame.object_ids, &frame.depth);
            let identified = frame.object_ids.iter().filter(|id| **id != 0).count();
            let sky_pixels = frame.width as usize * frame.height as usize - identified;
            assert!(
                identified > 0,
                "{map} {name}: 观察条件必须看到真实场景几何，禁止纯环境背景通过（identified=0）"
            );
            assert_eq!(frame.object_ids.len(), WIDTH as usize * HEIGHT as usize);
            let _ = (&c_hash, &id_hash, &d_hash);

            let stats = renderer.resident_stats().expect("resident stats");
            match &baseline_uploads {
                None => baseline_uploads = Some((stats.geometry_uploads, stats.texture_uploads)),
                Some((geo, tex)) => {
                    assert_eq!(stats.geometry_uploads, *geo, "{map} {name}: 同会话相机/对象状态变化不得重传几何");
                    assert_eq!(stats.texture_uploads, *tex, "{map} {name}: 同会话不得重传基础纹理");
                }
            }

            if name == "v1-spawn" && map == "cs_italy" {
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
                assert!(sky_pixels > 1000, "Italy 出生视角应可见天空区域，实际 id==0 像素 {sky_pixels}");
                assert!(clear_like * 2 < sky_pixels, "Italy 天空不得继续被清屏色替代：clear_like={clear_like}, sky={sky_pixels}");
                ctx.assertions.push(format!(
                    "{{\"map\":\"{map}\",\"check\":\"sky_not_clear_color\",\"sky_pixels\":{sky_pixels},\"clear_like\":{clear_like},\"passed\":true}}"
                ));
            }
            if name == "v6-return-spawn" {
                let (c0, ids0, d0) = spawn_frame.as_ref().expect("spawn frame");
                assert_eq!(&frame.object_ids, ids0, "{map} 返回出生视角后对象 ID 必须一致");
                assert_eq!(&frame.depth, d0, "{map} 返回出生视角后深度必须一致");
                let color_mismatch = frame.color.iter().zip(c0.iter()).filter(|(a, b)| a != b).count();
                assert_eq!(color_mismatch, 0, "{map} 返回出生视角后颜色必须一致，mismatch bytes={color_mismatch}");
            }
            ctx.record(&name, &snapshot, &capture, identified, sky_pixels, capture.frame.clone());
        }
        ctx.assertions.push(format!(
            "{{\"map\":\"{map}\",\"check\":\"same_session_six_observations\",\"runtime_steps\":{},\"views\":6,\"passed\":true}}",
            runtime.steps_committed()
        ));
        ctx.assertions.push(format!(
            "{{\"map\":\"{map}\",\"check\":\"non_empty_geometry_all_views\",\"views\":6,\"passed\":true}}"
        ));

        // 连续光照序列：由整数 light_step 驱动，正式入口仍是 scene_from_snapshot。
        if scene_has_animated_lightmaps(&scene) {
            let probes: [(u32, u64); 5] = [(0, 0), (12, 2), (30, 5), (48, 8), (60, 10)];
            let spawn_descriptor = session_descriptor(&scene, WIDTH, HEIGHT);
            let spawn_runtime = CsRuntime::from_descriptor(spawn_descriptor).expect("probe runtime");
            let spawn_state = spawn_runtime.state().expect("probe state");
            let mut candidates: Vec<(String, Vec3, f32, f32)> = vec![(
                "spawn".to_string(),
                spawn_state.eye(),
                spawn_state.yaw_rad,
                spawn_state.pitch_rad,
            )];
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
                let center = Vec3::new(c.x * s[0] + t[0], c.y * s[1] + t[1], c.z * s[2] + t[2]);
                let toward_spawn = spawn_state.eye().sub(center);
                let len = toward_spawn.length();
                let dir = if len > 1e-3 { toward_spawn.scale(1.0 / len) } else { Vec3::new(0.0, 0.0, 1.0) };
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
            let mut chosen: Option<(String, Vec3, f32, f32)> = None;
            let mut probe_log = Vec::new();
            for (label, eye, yaw, pitch) in &candidates {
                let mut descriptor = session_descriptor(&scene, WIDTH, HEIGHT);
                descriptor.spawn_eye = *eye;
                descriptor.spawn_yaw_rad = *yaw;
                descriptor.spawn_pitch_rad = *pitch;
                let mut rt = CsRuntime::from_descriptor(descriptor).expect("candidate runtime");
                let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 probe renderer");
                let mut hashes = Vec::new();
                let mut committed = 0u32;
                for (target, expected_light) in probes {
                    rt.run_fixed_steps(target - committed).expect("probe steps");
                    committed = target;
                    let snapshot = rt.presentation_snapshot(&scene).expect("probe snapshot");
                    assert_eq!(snapshot.light_step, expected_light, "light_step must be driven by committed steps");
                    let scene3d = scene_from_snapshot(&scene, &snapshot).expect("probe scene3d");
                    let captured = render_with(&mut renderer, &scene3d).expect("probe light frame");
                    hashes.push(sha256_hex(&captured.frame.color));
                }
                let distinct_probe = hashes.iter().collect::<std::collections::BTreeSet<_>>().len();
                probe_log.push(format!("{{\"map\":\"{map}\",\"view\":\"{label}\",\"distinct_frames\":{distinct_probe}}}"));
                if distinct_probe >= 2 {
                    chosen = Some((label.clone(), *eye, *yaw, *pitch));
                    break;
                }
            }
            let Some((label, eye, yaw, pitch)) = chosen else {
                panic!("{map} 存在动画 lightmap，但所有候选视角均未观察到可见光照变化: {probe_log:?}");
            };
            let mut descriptor = session_descriptor(&scene, WIDTH, HEIGHT);
            descriptor.spawn_eye = eye;
            descriptor.spawn_yaw_rad = yaw;
            descriptor.spawn_pitch_rad = pitch;
            let mut rt = CsRuntime::from_descriptor(descriptor).expect("light runtime");
            let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
            let mut hashes = Vec::new();
            let mut changed_ticks = 0usize;
            let mut committed = 0u32;
            let step0 = rt.presentation_snapshot(&scene).expect("step0 snapshot");
            let mut probe_scene3d = scene_from_snapshot(&scene, &step0).expect("step0 scene3d");
            for (tick, (target, expected_light)) in probes.iter().enumerate() {
                rt.run_fixed_steps(target - committed).expect("light steps");
                committed = *target;
                let snapshot = rt.presentation_snapshot(&scene).expect("light snapshot");
                assert_eq!(snapshot.light_step, *expected_light);
                let changed = update_lightmaps_at_step(&mut probe_scene3d, &scene, snapshot.light_step);
                if changed > 0 {
                    changed_ticks += 1;
                }
                let scene3d = scene_from_snapshot(&scene, &snapshot).expect("light scene3d");
                let captured = render_with(&mut renderer, &scene3d).expect("light frame");
                let hash = sha256_hex(&captured.frame.color);
                if let Some(dir) = &out_dir {
                    let out = dir.join(format!("{map}-light-{tick:03}.png"));
                    let owned = CapturedFrame { frame: captured.frame, backend: captured.backend.clone() };
                    let _ = write_capture(&out, &owned).expect("write light capture");
                }
                hashes.push(hash);
            }
            let distinct = hashes.iter().collect::<std::collections::BTreeSet<_>>().len();
            assert!(distinct >= 2, "{map} 连续光照序列应产生可见变化，实际只有 {distinct} 种帧");
            assert!(changed_ticks >= 1, "{map} 连续光照序列至少一个 tick 应更新动态 lightmap");
            ctx.assertions.push(format!(
                "{{\"map\":\"{map}\",\"check\":\"continuous_light_sequence\",\"view\":\"{label}\",\"frames\":5,\"light_steps\":[0,2,5,8,10],\"distinct_frames\":{distinct},\"changed_ticks\":{changed_ticks},\"passed\":true}}"
            ));
        } else {
            ctx.assertions.push(format!(
                "{{\"map\":\"{map}\",\"check\":\"continuous_light_sequence\",\"applicable\":false,\"reason\":\"map_has_no_animated_lightmap_styles\"}}"
            ));
        }

        all_entries.extend(ctx.entries);
        all_assertions.extend(ctx.assertions);
    }

    if let Some(dir) = &out_dir {
        let json = format!(
            "{{\"suite\":\"cs.g2.real_map_matrix\",\"build\":{},\"maps\":[\"cs_italy\",\"cs_havana\",\"cs_747\"],\"sessions_per_map\":1,\"viewpoints_per_map\":6,\"entries\":[{}],\"assertions\":[{}]}}",
            build_identity_json(),
            all_entries.join(","),
            all_assertions.join(",")
        );
        std::fs::write(dir.join("matrix.json"), json).expect("write matrix.json");
    }
}
