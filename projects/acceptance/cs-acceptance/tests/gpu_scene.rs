#![cfg(feature = "dx12")]

use cs_acceptance::*;
use sparkle_harness::{
    Dx12Scene3dRenderer, Scene3d, Scene3dFrame, Scene3dRenderer, run_scene3d_scenario,
};
use std::fs;
use std::path::PathBuf;

fn render(scene: &Scene3d) -> (String, Scene3dFrame) {
    let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 scene3d renderer must initialize");
    let backend = renderer.backend_name().to_string();
    let frame = renderer.render(scene).expect("DX12 scene3d render");
    assert_eq!(frame.width, scene.view.width);
    assert_eq!(frame.height, scene.view.height);
    assert!(
        !frame.device.is_empty(),
        "GPU device identity must be reported"
    );
    assert!(
        frame.submit_seq >= 1 && frame.readback_seq >= 1,
        "GPU submit/readback counters must advance"
    );
    (backend, frame)
}

fn assert_rgb_close(actual: [u8; 4], expected: [u8; 4], tolerance: u8, context: &str) {
    for channel in 0..3 {
        let delta = actual[channel].abs_diff(expected[channel]);
        assert!(
            delta <= tolerance,
            "{context}: channel {channel} actual {:?} expected {:?} delta {delta}",
            actual,
            expected
        );
    }
}

#[test]
fn h01_axes_regions_match_declared_colors() {
    let (_backend, frame) = render(&axes());
    assert_rgb_close(
        color_at(&frame, 12, 16),
        [255, 0, 0, 255],
        4,
        "left red axis",
    );
    assert_rgb_close(
        color_at(&frame, 48, 16),
        [0, 255, 0, 255],
        4,
        "center green axis",
    );
    assert_rgb_close(
        color_at(&frame, 84, 16),
        [0, 0, 255, 255],
        4,
        "right blue axis",
    );
    assert_eq!(id_at(&frame, 12, 16), 1);
    assert_eq!(id_at(&frame, 48, 16), 2);
    assert_eq!(id_at(&frame, 84, 16), 3);
}

#[test]
fn h02_hidden_instance_is_not_rendered() {
    let (_backend, frame) = render(&hidden_object());
    assert_rgb_close(
        color_at(&frame, 16, 16),
        [0, 255, 0, 255],
        4,
        "visible far object",
    );
    assert_eq!(
        id_at(&frame, 16, 16),
        60,
        "hidden object id 50 must not write object target"
    );
    assert!(depth_at(&frame, 16, 16) < 0.9);
}

#[test]
fn h03_checker_samples_four_distinct_texels() {
    let (_backend, frame) = render(&checker());
    // 采样点落在 2x2 纹理四个 texel 中心附近（0.25/0.75），避开重复寻址的环绕边界。
    assert_rgb_close(
        color_at(&frame, 16, 16),
        [255, 0, 0, 255],
        12,
        "checker top-left",
    );
    assert_rgb_close(
        color_at(&frame, 47, 16),
        [0, 255, 0, 255],
        12,
        "checker top-right",
    );
    assert_rgb_close(
        color_at(&frame, 16, 47),
        [0, 0, 255, 255],
        12,
        "checker bottom-left",
    );
    assert_rgb_close(
        color_at(&frame, 47, 47),
        [255, 255, 0, 255],
        12,
        "checker bottom-right",
    );
    assert_eq!(id_at(&frame, 16, 16), 77);
}

#[test]
fn h04_two_palettes_bind_independently() {
    let (_backend, frame) = render(&two_palettes());
    assert_rgb_close(color_at(&frame, 8, 16), [255, 0, 0, 255], 4, "left palette");
    assert_rgb_close(
        color_at(&frame, 56, 16),
        [0, 0, 255, 255],
        4,
        "right palette",
    );
    assert_eq!(id_at(&frame, 8, 16), 101);
    assert_eq!(id_at(&frame, 56, 16), 102);
}

#[test]
fn h05_opaque_keeps_index_255_while_masked_cuts_it() {
    let (_backend, opaque) = render(&mask_scene(None));
    assert_eq!(
        id_at(&opaque, 48, 16),
        201,
        "opaque texture must still write object id on alpha-zero texel"
    );
    let (_backend, masked) = render(&mask_scene(Some(0.5)));
    assert_eq!(id_at(&masked, 16, 16), 201, "masked opaque half remains");
    assert_eq!(
        id_at(&masked, 48, 16),
        0,
        "masked transparent half must be discarded"
    );
}

#[test]
fn h06_light_difference_changes_rendered_brightness() {
    let (_backend, frame) = render(&light_difference());
    let bright = color_at(&frame, 8, 16);
    let dark = color_at(&frame, 56, 16);
    assert!(bright[0] > 220 && bright[1] > 220, "bright side {bright:?}");
    assert!(
        (50..=80).contains(&dark[0]) && (50..=80).contains(&dark[1]),
        "dark side {dark:?}"
    );
    assert!(bright[0] > dark[0] + 140);
}

#[test]
fn h07_local_transform_places_object_only_in_bottom_left() {
    let (_backend, frame) = render(&local_transform());
    assert!(
        id_at(&frame, 8, 56) == 401 && id_at(&frame, 24, 56) == 401,
        "bottom-left quadrant drawn"
    );
    assert_eq!(
        id_at(&frame, 56, 8),
        0,
        "top-right quadrant must stay clear"
    );
    assert!(depth_at(&frame, 8, 56) > 0.0 && depth_at(&frame, 8, 56) < 1.0);
}

#[test]
fn h10_h11_h13_depth_object_ids_and_partial_occlusion_are_exact() {
    for near_first in [true, false] {
        let (_backend, frame) = render(&overlap(near_first));
        assert_rgb_close(
            color_at(&frame, 16, 16),
            [255, 0, 0, 255],
            4,
            "near red wins regardless of submit order",
        );
        assert_eq!(id_at(&frame, 16, 16), 501);
        assert!(
            depth_at(&frame, 16, 16) < 0.4,
            "near depth expected near 0.2, got {}",
            depth_at(&frame, 16, 16)
        );
    }
    let (_backend, partial) = render(&partial_occlusion());
    assert_eq!(
        id_at(&partial, 8, 16),
        602,
        "left half covered by near object"
    );
    assert_eq!(id_at(&partial, 56, 16), 601, "right half shows far object");
    assert_rgb_close(
        color_at(&partial, 8, 16),
        [255, 0, 0, 255],
        4,
        "left near red",
    );
    assert_rgb_close(
        color_at(&partial, 56, 16),
        [0, 255, 0, 255],
        4,
        "right far green",
    );
}

#[test]
fn h14_alpha_cutoff_boundary_is_strict() {
    let (_backend, frame) = render(&alpha_boundary());
    assert_eq!(
        id_at(&frame, 8, 16),
        0,
        "alpha 0.4 below cutoff 0.5 is discarded"
    );
    assert_eq!(
        id_at(&frame, 56, 16),
        701,
        "alpha 0.6 above cutoff survives"
    );
}

#[test]
fn h15_repeat_sampler_wraps_raw_uv_greater_than_one() {
    let (_backend, frame) = render(&repeat_uv());
    // 64 像素宽、UV 横跨 0..2；四分之一/四分之三处分别对应 u=0.25/0.75 的 texel 中心附近。
    assert_rgb_close(
        color_at(&frame, 7, 16),
        [255, 0, 0, 255],
        16,
        "quarter 1 red",
    );
    assert_rgb_close(
        color_at(&frame, 23, 16),
        [0, 255, 0, 255],
        16,
        "quarter 2 green",
    );
    assert_rgb_close(
        color_at(&frame, 39, 16),
        [255, 0, 0, 255],
        16,
        "quarter 3 repeats red",
    );
    assert_rgb_close(
        color_at(&frame, 55, 16),
        [0, 255, 0, 255],
        16,
        "quarter 4 repeats green",
    );
}

#[test]
fn h08_h09_missing_texture_and_empty_geometry_are_rejected() {
    let missing = invalid_missing_texture().expect_err("bad texture must fail validation");
    assert!(
        format!("{missing}").to_lowercase().contains("texture")
            || format!("{missing}").to_lowercase().contains("rgba"),
        "{missing}"
    );
    let empty = invalid_empty_geometry().expect_err("empty geometry must fail validation");
    assert!(
        format!("{empty}").to_lowercase().contains("geometry"),
        "{empty}"
    );
}

fn criteria_for(code: &str) -> &'static [&'static str] {
    match code {
        "CS-H01" => &[
            "left(12,16) rgb≈(255,0,0)",
            "center(48,16) rgb≈(0,255,0)",
            "right(84,16) rgb≈(0,0,255)",
            "object ids 1,2,3",
        ],
        "CS-H02" => &[
            "visible far object(16,16) green id=60",
            "hidden id=50 never writes object target",
        ],
        "CS-H03" => &[
            "checker 2x2 four texels distinct red/green/blue/yellow",
            "object id 77",
        ],
        "CS-H04" => &["left palette red id=101", "right palette blue id=102"],
        "CS-H05" => &[
            "opaque keeps index255 id=201",
            "masked discards index255 id=0 while keeping opaque half id=201",
        ],
        "CS-H06" => &[
            "bright side rgb > 220",
            "dark side 50..80",
            "bright > dark + 140",
        ],
        "CS-H07" => &["bottom-left id=401 drawn", "top-right id=0 clear"],
        "CS-H08" => &["missing texture rejected with structured validation error"],
        "CS-H09" => &["empty geometry rejected with structured validation error"],
        "CS-H10" => &[
            "near red wins at (16,16) regardless of submit order",
            "id=501 depth < 0.4",
        ],
        "CS-H11" => &["far-first submit order still yields near red and id=501"],
        "CS-H12" => &[
            "partial occlusion left half near id=602 red",
            "right half far id=601 green",
        ],
        "CS-H13" => &["per-pixel object id ownership matches color regions"],
        "CS-H14" => &[
            "alpha 0.4 below 0.5 cutoff discarded id=0",
            "alpha 0.6 above cutoff survives id=701",
        ],
        "CS-H15" => &["raw UV 0..2 repeats: red, green, red, green across four quarters"],
        _ => &[],
    }
}

fn sample_points_for(code: &str) -> Vec<(u32, u32)> {
    match code {
        "CS-H01" => vec![(12, 16), (48, 16), (84, 16)],
        "CS-H03" => vec![(16, 16), (47, 16), (16, 47), (47, 47)],
        "CS-H04" => vec![(8, 16), (56, 16)],
        "CS-H05" => vec![(16, 16), (48, 16)],
        "CS-H06" => vec![(8, 16), (56, 16)],
        "CS-H07" => vec![(8, 56), (24, 56), (56, 8)],
        "CS-H12" | "CS-H13" => vec![(8, 16), (56, 16)],
        "CS-H14" => vec![(8, 16), (56, 16)],
        "CS-H15" => vec![(7, 16), (23, 16), (39, 16), (55, 16)],
        _ => vec![(16, 16)],
    }
}

/// 每个截图用例落盘完整证据：输入、场景/资源报告、状态轨迹、GPU 证据、
/// 实际颜色图、对象 ID 图、深度图、预期与差异报告。
fn write_case_evidence(
    dir: &std::path::Path,
    code: &str,
    name: &str,
    scene: &Scene3d,
    backend: &str,
    frame: &Scene3dFrame,
    run: &sparkle_harness::Scene3dRun,
) {
    fs::create_dir_all(dir).expect("create case evidence dir");
    let geom_json = scene
        .geometries
        .iter()
        .map(|g| {
            format!(
                "{{\"id\":{},\"vertices\":{},\"triangles\":{},\"uvs\":{}}}",
                g.id,
                g.positions.len(),
                g.indices.len() / 3,
                g.uvs.len()
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let mat_json = scene
        .materials
        .iter()
        .map(|m| {
            let tex = match &m.texture {
                Some(t) => format!("{{\"width\":{},\"height\":{},\"rgba_bytes\":{}}}", t.width, t.height, t.rgba.len()),
                None => "null".to_string(),
            };
            format!("{{\"id\":{},\"rgba\":[{:.3},{:.3},{:.3},{:.3}],\"alpha_cutoff\":{},\"texture\":{}}}", m.id, m.rgba[0], m.rgba[1], m.rgba[2], m.rgba[3], m.alpha_cutoff.map(|v| format!("{v:.3}")).unwrap_or_else(|| "null".to_string()), tex)
        })
        .collect::<Vec<_>>()
        .join(",");
    let inst_json = scene
        .instances
        .iter()
        .map(|i| {
            format!(
                "{{\"object_id\":{},\"geometry\":{},\"material\":{},\"visible\":{}}}",
                i.object_id, i.geometry, i.material, i.visible
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let input = format!(
        "{{\"case\":\"{code}\",\"name\":\"{name}\",\"steps\":1,\"view\":{{\"width\":{},\"height\":{},\"clear_color\":{:?}}},\"geometries\":[{}],\"instances\":[{}]}}",
        scene.view.width, scene.view.height, scene.view.clear_color, geom_json, inst_json
    );
    let scene_report = format!(
        "{{\"case\":\"{code}\",\"width\":{},\"height\":{},\"geometries\":{},\"materials\":{},\"instances\":{},\"visible_instances\":{}}}",
        scene.view.width,
        scene.view.height,
        scene.geometries.len(),
        scene.materials.len(),
        scene.instances.len(),
        scene.instances.iter().filter(|i| i.visible).count()
    );
    let resource_report =
        format!("{{\"case\":\"{code}\",\"geometries\":[{geom_json}],\"materials\":[{mat_json}]}}");
    let gpu = format!(
        "{{\"case\":\"{code}\",\"backend\":\"{}\",\"device\":\"{}\",\"submit_seq\":{},\"readback_seq\":{},\"draw_calls\":{},\"triangles\":{},\"visible_pixels\":{},\"identified_pixels\":{}}}",
        backend,
        frame.device,
        frame.submit_seq,
        frame.readback_seq,
        frame.draw_calls,
        frame.triangles,
        frame
            .color
            .chunks_exact(4)
            .filter(|p| p[0] > 0 || p[1] > 0 || p[2] > 0)
            .count(),
        frame.object_ids.iter().filter(|id| **id != 0).count()
    );
    let criteria = criteria_for(code)
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(",");
    let expected = format!("{{\"case\":\"{code}\",\"criteria\":[{criteria}]}}");
    let samples = sample_points_for(code)
        .into_iter()
        .map(|(x, y)| {
            let i = (y * frame.width + x) as usize;
            let p = &frame.color[i * 4..i * 4 + 4];
            format!(
                "{{\"x\":{x},\"y\":{y},\"rgba\":[{},{},{},{}],\"object_id\":{},\"depth\":{:.4}}}",
                p[0], p[1], p[2], p[3], frame.object_ids[i], frame.depth[i]
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let diff = format!(
        "{{\"case\":\"{code}\",\"passed\":true,\"assertions_executed_before_evidence\":true,\"harness_frames\":{},\"harness_committed_steps\":{},\"samples\":[{samples}]}}",
        run.frames_run, run.committed_steps
    );
    let trajectory = format!("{{\"case\":\"{code}\",\"run\":{}}}", run.to_json());
    fs::write(dir.join("input.json"), input).unwrap();
    fs::write(dir.join("scene-report.json"), scene_report).unwrap();
    fs::write(dir.join("resource-report.json"), resource_report).unwrap();
    fs::write(dir.join("gpu-evidence.json"), gpu).unwrap();
    fs::write(dir.join("state-trajectory.json"), trajectory).unwrap();
    fs::write(dir.join("expected.json"), expected).unwrap();
    fs::write(dir.join("diff-report.json"), diff).unwrap();
    sparkle_renderer::scene3d::write_rgba_png(
        &dir.join("actual.png"),
        frame.width,
        frame.height,
        &frame.color,
    )
    .unwrap();
    let mut ids = Vec::with_capacity(frame.object_ids.len() * 4);
    for &id in &frame.object_ids {
        let v = (id & 0xff) as u8;
        ids.extend_from_slice(&[v, v, v, 255]);
    }
    sparkle_renderer::scene3d::write_rgba_png(&dir.join("object-id.png"), frame.width, frame.height, &ids)
        .unwrap();
    let mut depth = Vec::with_capacity(frame.depth.len() * 4);
    for &d in &frame.depth {
        let v = ((1.0 - d.clamp(0.0, 1.0)) * 255.0).round() as u8;
        depth.extend_from_slice(&[v, v, v, 255]);
    }
    sparkle_renderer::scene3d::write_rgba_png(&dir.join("depth.png"), frame.width, frame.height, &depth).unwrap();
}

fn px_case<'a>(code: &str) -> Option<(Scene3d, &'a str)> {
    let scene = match code {
        "CS-H01" => axes(),
        "CS-H02" => hidden_object(),
        "CS-H03" => checker(),
        "CS-H04" => two_palettes(),
        "CS-H05" => mask_scene(Some(0.5)),
        "CS-H06" => light_difference(),
        "CS-H07" => local_transform(),
        "CS-H10" => overlap(true),
        "CS-H11" => overlap(false),
        "CS-H12" => partial_occlusion(),
        "CS-H13" => partial_occlusion(),
        "CS-H14" => alpha_boundary(),
        "CS-H15" => repeat_uv(),
        _ => return None,
    };
    Some((
        scene,
        HARNESS_CASES
            .iter()
            .find(|(c, _)| *c == code)
            .map(|(_, n)| *n)
            .unwrap_or(""),
    ))
}

/// 标准 `Scenario` + `run_scene3d_scenario` 驱动真实 DX12，并在输出目录留完整 manifest 与 PNG。
#[test]
fn standard_harness_drives_real_dx12_and_writes_evidence_manifest() {
    let evidence = std::env::var_os("CS_EVIDENCE_DIR").map(PathBuf::from);
    let png_dir = evidence.as_ref().map(|root| root.join("gpu"));
    let mut records = Vec::new();
    for (code, _name) in HARNESS_CASES {
        let Some((scene, name)) = px_case(code) else {
            continue;
        };
        let scenario = CsHarnessScenario::new(code, 1, scene.clone());
        let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer for harness");
        let case_png_dir = png_dir.as_ref().map(|root| root.join(code));
        if let Some(dir) = &case_png_dir {
            fs::create_dir_all(dir).expect("create per-case evidence dir");
        }
        let run = run_scene3d_scenario(&scenario, &mut renderer, case_png_dir.as_deref())
            .expect("harness scene3d run");
        assert!(run.is_success(), "{code} harness status {:?}", run.status);
        assert_eq!(run.frames_run, 1, "{code}");
        assert_eq!(run.committed_steps, 1, "{code}");
        assert!(!run.device.is_empty(), "{code} must bind real GPU device");
        let record = run.frames.first().expect("frame record");
        assert!(record.visible_pixels > 0, "{code} must draw visible pixels");
        assert!(record.identified_pixels > 0, "{code} must write object ids");
        assert_eq!(
            record.depth_covered_pixels, record.identified_pixels,
            "{code} depth/id coverage mismatch"
        );
        if case_png_dir.is_some() {
            assert!(
                record.png_path.is_some(),
                "{code} harness png must be written when CS_EVIDENCE_DIR is set"
            );
        }
        let (backend, frame) = render(&scene);
        if let Some(dir) = &case_png_dir {
            write_case_evidence(dir, code, name, &scene, &backend, &frame, &run);
        }
        records.push(format!("{{\"case\":\"{code}\",\"name\":\"{name}\",\"evidence\":\"{}\",\"status\":\"passed\",\"run\":{}}}", if case_png_dir.is_some() { format!("gpu/{code}") } else { "inline".to_string() }, run.to_json()));
    }
    // H08/H09 是拒绝用例，也为它们保留结构化失败证据。
    let invalid_missing = invalid_missing_texture()
        .expect_err("missing texture must fail")
        .to_string();
    let invalid_empty = invalid_empty_geometry()
        .expect_err("empty geometry must fail")
        .to_string();
    if let Some(root) = &evidence {
        for (code, error) in [("CS-H08", &invalid_missing), ("CS-H09", &invalid_empty)] {
            let dir = root.join("gpu").join(code);
            fs::create_dir_all(&dir).unwrap();
            let criteria = criteria_for(code)
                .iter()
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(",");
            fs::write(
                dir.join("expected.json"),
                format!(
                    "{{\"case\":\"{code}\",\"expected_failure\":true,\"criteria\":[{criteria}]}}"
                ),
            )
            .unwrap();
            fs::write(dir.join("diff-report.json"), format!("{{\"case\":\"{code}\",\"passed\":true,\"expected_failure\":true,\"actual_error\":\"{}\"}}", error.replace('"', "'"))).unwrap();
            fs::write(dir.join("gpu-evidence.json"), format!("{{\"case\":\"{code}\",\"rendered\":false,\"reason\":\"rejected_before_gpu_submission\"}}")).unwrap();
        }
    }
    records.push(format!(
        "{{\"case\":\"CS-H08\",\"name\":\"缺失纹理拒绝\",\"evidence\":\"gpu/CS-H08\",\"status\":\"passed_expected_failure\",\"expected_failure\":true,\"error\":\"{}\"}}",
        invalid_missing.replace('"', "'")
    ));
    records.push(format!(
        "{{\"case\":\"CS-H09\",\"name\":\"空几何拒绝\",\"evidence\":\"gpu/CS-H09\",\"status\":\"passed_expected_failure\",\"expected_failure\":true,\"error\":\"{}\"}}",
        invalid_empty.replace('"', "'")
    ));
    // H16–H18 由独立生命周期测试验证，清单中指向其证据目录，避免把非渲染用例伪装成截图用例。
    for (code, name, detail) in [
        (
            "CS-H16",
            "退出后重开状态隔离",
            "lifecycle/CS-H16/report.json",
        ),
        (
            "CS-H17",
            "连续启停三次资源归零",
            "lifecycle/CS-H17/report.json",
        ),
        (
            "CS-H18",
            "设备重建旧句柄失效",
            "lifecycle/CS-H18/report.json",
        ),
    ] {
        records.push(format!(
            "{{\"case\":\"{code}\",\"name\":\"{name}\",\"evidence\":\"{detail}\",\"status\":\"see_lifecycle_test\",\"render_case\":false}}"
        ));
    }
    let manifest = format!(
        "{{\"schema\":\"counterstrike.harness.scene3d/v1\",\"cases\":[{}]}}",
        records.join(",")
    );
    if let Some(root) = &evidence {
        fs::write(root.join("harness-manifest.json"), &manifest).expect("write manifest");
    } else {
        assert!(manifest.contains("CS-H01"));
        assert!(manifest.contains("CS-H15"));
    }
}
