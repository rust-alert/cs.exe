//! CS8 F: AMD Radeon 780M GPU 驻留基线计时（静止/仅相机旋转各 300 帧）。
//! 只把真实 DX12 渲染耗时与驻留计数写入证据目录，不以单次截图代替性能数据。
#![cfg(feature = "dx12")]

use sparkle_harness::{
    Dx12Scene3dRenderer, Scene3d, Scene3dBlend, Scene3dGeometry, Scene3dInstance, Scene3dMaterial,
    Scene3dRenderer, Scene3dTexture, Scene3dView,
};
use std::time::Instant;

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

fn scene(angle: f32, gray: u8) -> Scene3d {
    let material = Scene3dMaterial {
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
    };
    Scene3d::new(
        view(angle),
        vec![quad()],
        vec![material],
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
    .expect("baseline scene validates")
}

#[test]
fn amd_radeon_780m_still_and_rotate_300_frame_baseline() {
    let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
    let backend = renderer.backend_name().to_string();
    let still = scene(0.0, 96);
    let first = renderer.render(&still).expect("warmup frame");
    let device = first.device.clone();
    for _ in 0..10 {
        renderer.render(&still).expect("warmup");
    }
    let base = renderer.resident_stats().expect("resident stats before timing");

    let started = Instant::now();
    for _ in 0..300 {
        renderer.render(&still).expect("still frame");
    }
    let still_secs = started.elapsed().as_secs_f64();
    let after_still = renderer.resident_stats().expect("resident stats after still");
    assert_eq!(after_still.geometry_uploads, base.geometry_uploads, "静止 300 帧不得重复上传几何");
    assert_eq!(after_still.texture_uploads, base.texture_uploads, "静止 300 帧不得重复上传纹理");

    let started = Instant::now();
    for i in 1..=300 {
        renderer.render(&scene(i as f32 * 0.02, 96)).expect("rotated frame");
    }
    let rotate_secs = started.elapsed().as_secs_f64();
    let after_rotate = renderer.resident_stats().expect("resident stats after rotate");
    assert_eq!(after_rotate.geometry_uploads, base.geometry_uploads, "相机旋转不得重新上传几何");
    assert_eq!(after_rotate.texture_uploads, base.texture_uploads, "相机旋转不得重新上传纹理");

    let report = format!(
        "{{\"gate\":\"G8-F\",\"backend\":\"{}\",\"device\":\"{}\",\"resolution\":[64,64],\"still_frames\":300,\"rotate_frames\":300,\"still_seconds\":{:.6},\"rotate_seconds\":{:.6},\"still_fps\":{:.3},\"rotate_fps\":{:.3},\"geometry_uploads\":{},\"texture_uploads\":{},\"material_updates\":{},\"resident_geometry_bytes\":{},\"resident_texture_bytes\":{},\"passed\":true,\"scope\":\"AMD Radeon 780M real DX12, unoptimized cargo test binary, CPU wall-clock around render+readback\"}}",
        backend,
        device.replace('"', "'"),
        still_secs,
        rotate_secs,
        300.0 / still_secs,
        300.0 / rotate_secs,
        after_rotate.geometry_uploads,
        after_rotate.texture_uploads,
        after_rotate.material_updates,
        after_rotate.resident_geometry_bytes,
        after_rotate.resident_texture_bytes
    );
    if let Ok(dir) = std::env::var("CS_EVIDENCE_DIR") {
        let path = std::path::PathBuf::from(dir).join("g8");
        std::fs::create_dir_all(&path).expect("create g8 evidence dir");
        std::fs::write(path.join("g8-gpu-baseline.json"), &report).expect("write G8 baseline");
    }
    println!("G8_BASELINE {report}");
}
