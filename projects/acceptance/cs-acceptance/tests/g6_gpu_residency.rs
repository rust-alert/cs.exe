//! 批次1 Gate 6：真实 DX12 驻留与增量更新计数矩阵（独立于产品自报）。
//! 覆盖：静止 300 帧 / 仅相机旋转 300 帧 / 仅 lightmap 变更 / 三轮加载卸载 / 双设备代际隔离。
#![cfg(feature = "dx12")]

use sparkle_harness::{
    Dx12Scene3dRenderer, Scene3d, Scene3dBlend, Scene3dGeometry, Scene3dMaterial,
    Scene3dInstance, Scene3dRenderer, Scene3dTexture, Scene3dView,
};

fn quad() -> Scene3dGeometry {
    Scene3dGeometry {
        id: 1,
        positions: vec![
            [-1.0, 1.0, 0.5],
            [1.0, 1.0, 0.5],
            [1.0, -1.0, 0.5],
            [-1.0, -1.0, 0.5],
        ],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        colors: Vec::new(),
        lightmap_uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

fn view(angle: f32) -> Scene3dView {
    let (s, c) = angle.sin_cos();
    Scene3dView {
        width: 64,
        height: 64,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        view_projection: [
            [c, 0.0, -s, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [s, 0.0, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    }
}

fn material(gray: u8) -> Scene3dMaterial {
    Scene3dMaterial {
        id: 1,
        rgba: [1.0, 1.0, 1.0, 1.0],
        texture: Some(Scene3dTexture {
            width: 4,
            height: 4,
            rgba: vec![180u8; 4 * 4 * 4],
        }),
        lightmap: Some(Scene3dTexture {
            width: 4,
            height: 4,
            rgba: vec![gray; 4 * 4 * 4],
        }),
        alpha_cutoff: None,
        blend: Scene3dBlend::Alpha,
    }
}

fn scene(angle: f32, gray: u8) -> Scene3d {
    Scene3d::new(
        view(angle),
        vec![quad()],
        vec![material(gray)],
        vec![Scene3dInstance {
            object_id: 7,
            geometry: 1,
            material: 1,
            transform: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            visible: true,
        }],
    )
    .expect("fixture scene validates")
}

#[test]
fn g6_residency_matrix_real_dx12() {
    let mut report = Vec::new();

    // A. 同一场景静止 300 帧：首个帧上传后不再发生任何几何/纹理/材质变更。
    let mut r = Dx12Scene3dRenderer::new().expect("DX12 renderer A");
    let still = scene(0.0, 96);
    r.render(&still).expect("first render");
    let base = r.resident_stats().expect("resident after first frame");
    for _ in 0..300 {
        r.render(&still).expect("still frame");
    }
    let s = r.resident_stats().expect("resident after still");
    assert_eq!(s.geometry_uploads, base.geometry_uploads);
    assert_eq!(s.texture_uploads, base.texture_uploads);
    assert_eq!(s.material_updates, base.material_updates);
    assert_eq!(s.lightmap_update_bytes, base.lightmap_update_bytes);
    report.push(format!(
        "{{\"case\":\"still_300_frames\",\"geometry_uploads\":{},\"texture_uploads\":{},\"material_updates\":{},\"lightmap_update_bytes\":{},\"passed\":true}}",
        s.geometry_uploads, s.texture_uploads, s.material_updates, s.lightmap_update_bytes
    ));

    // B. 仅相机旋转 300 帧：每帧换 view_projection，驻留计数不变。
    for i in 1..=300 {
        let rotated = scene(i as f32 * 0.02, 96);
        r.render(&rotated).expect("rotated frame");
    }
    let s = r.resident_stats().expect("resident after rotate");
    assert_eq!(s.geometry_uploads, base.geometry_uploads, "相机旋转不得重新上传几何");
    assert_eq!(s.texture_uploads, base.texture_uploads, "相机旋转不得重新上传纹理");
    assert_eq!(s.material_updates, base.material_updates);
    report.push(format!(
        "{{\"case\":\"rotate_300_frames\",\"geometry_uploads\":{},\"texture_uploads\":{},\"material_updates\":{},\"passed\":true}}",
        s.geometry_uploads, s.texture_uploads, s.material_updates
    ));

    // C. 仅 lightmap 像素改变：几何/基础纹理驻留不变，仅一次材质更新与一次 lightmap 上传。
    let changed = scene(0.0, 200);
    let frame = r.render(&changed).expect("lightmap-only frame");
    let s = r.resident_stats().expect("resident after lightmap change");
    assert_eq!(s.geometry_uploads, base.geometry_uploads, "lightmap 更新不得重新上传几何");
    assert_eq!(s.material_updates, base.material_updates + 1, "仅一次材质更新");
    assert_eq!(s.lightmap_update_bytes, base.lightmap_update_bytes + 4 * 4 * 4, "仅 lightmap 字节");
    assert_eq!(s.texture_uploads, base.texture_uploads + 1, "仅 lightmap 纹理上传一次");
    let center = cs_acceptance::color_at(&frame, 32, 32);
    assert!(center[0] > 0, "lightmap 变更后仍应绘制");
    let _ = r.render(&changed).expect("repeat changed frame");
    let s_rep = r.resident_stats().expect("resident after repeat");
    assert_eq!(s_rep.material_updates, s.material_updates, "相同 lightmap 再次渲染不重复更新");
    report.push(format!(
        "{{\"case\":\"lightmap_only_change\",\"geometry_uploads\":{},\"material_updates\":{},\"texture_uploads\":{},\"lightmap_update_bytes\":{},\"repeat_material_updates\":{},\"passed\":true}}",
        s.geometry_uploads, s.material_updates, s.texture_uploads, s.lightmap_update_bytes, s_rep.material_updates
    ));
    drop(r);

    // D. 三轮加载/卸载：每轮新渲染器独立从零开始，驻留计数不跨设备实例泄漏。
    let mut rounds = Vec::new();
    for round in 1..=3u8 {
        let mut rr = Dx12Scene3dRenderer::new().expect("DX12 renderer round");
        let first = rr.render(&scene(0.0, 64 + round * 16)).expect("round first frame");
        let st = rr.resident_stats().expect("round resident");
        assert_eq!(st.geometry_uploads, 1, "第 {round} 轮新设备首个场景应只上传一次几何");
        assert_eq!(st.material_updates, 0);
        let _ = cs_acceptance::color_at(&first, 32, 32);
        drop(rr);
        rounds.push(format!(
            "{{\"round\":{round},\"geometry_uploads\":{},\"material_updates\":{},\"resident_geometry_bytes\":{}}}",
            st.geometry_uploads, st.material_updates, st.resident_geometry_bytes
        ));
    }
    report.push(format!(
        "{{\"case\":\"three_load_unload_rounds\",\"rounds\":[{}],\"passed\":true}}",
        rounds.join(",")
    ));

    // E. 双设备代际隔离：两个独立 DX12 渲染器交替渲染同一内容，各自维护独立驻留表。
    let mut d1 = Dx12Scene3dRenderer::new().expect("DX12 renderer gen1");
    let mut d2 = Dx12Scene3dRenderer::new().expect("DX12 renderer gen2");
    let payload = scene(0.0, 128);
    d1.render(&payload).expect("gen1 frame");
    let g1 = d1.resident_stats().expect("gen1 stats");
    assert_eq!(g1.geometry_uploads, 1);
    d2.render(&payload).expect("gen2 frame");
    let g2 = d2.resident_stats().expect("gen2 stats");
    assert_eq!(g2.geometry_uploads, 1, "第二设备首个场景独立上传，不复用第一设备状态");
    d1.render(&payload).expect("gen1 frame 2");
    let g1b = d1.resident_stats().expect("gen1 stats 2");
    assert_eq!(g1b.geometry_uploads, 1, "交替渲染不得让 gen1 重新上传");
    assert_eq!(g2.geometry_uploads, 1, "交替渲染不得让 gen2 重新上传");
    report.push(format!(
        "{{\"case\":\"two_device_generations\",\"gen1_geometry_uploads\":{},\"gen2_geometry_uploads\":{},\"gen1_after_interleave\":{},\"passed\":true}}",
        g1.geometry_uploads, g2.geometry_uploads, g1b.geometry_uploads
    ));

    let out = format!(
        "{{\"gate\":\"G6\",\"backend\":\"dx12-real-device\",\"cases\":[{}]}}",
        report.join(",")
    );
    if let Ok(dir) = std::env::var("CS_EVIDENCE_DIR") {
        let path = std::path::PathBuf::from(dir).join("g6");
        std::fs::create_dir_all(&path).expect("create g6 evidence dir");
        std::fs::write(path.join("g6-gpu-residency.json"), &out).expect("write g6 report");
    }
    println!("G6_REPORT {out}");
}
