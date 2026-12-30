#![cfg(feature = "dx12")]

use sparkle_harness::{
    Dx12Scene3dRenderer, Scene3d, Scene3dBlend, Scene3dGeometry, Scene3dMaterial,
    Scene3dInstance, Scene3dRenderer, Scene3dTexture, Scene3dView,
};

fn solid_quad() -> Scene3dGeometry {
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

fn view() -> Scene3dView {
    Scene3dView {
        width: 32,
        height: 32,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        view_projection: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    }
}

fn material(id: u64, rgba: [f32; 4], blend: Scene3dBlend) -> Scene3dMaterial {
    Scene3dMaterial {
        id,
        rgba,
        texture: None,
        lightmap: None,
        alpha_cutoff: None,
        blend,
    }
}

fn instance(object_id: u32, material_id: u64) -> Scene3dInstance {
    Scene3dInstance {
        object_id,
        geometry: 1,
        material: material_id,
        transform: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
        visible: true,
    }
}

#[test]
fn cs7_additive_blends_over_opaque_and_does_not_write_depth() {
    let scene = Scene3d::new(
        view(),
        vec![solid_quad()],
        vec![
            material(1, [0.25, 0.125, 0.125, 1.0], Scene3dBlend::Alpha),
            material(2, [1.0, 0.5, 0.25, 0.5], Scene3dBlend::Additive),
        ],
        // Deliberately submit the additive instance first: renderer sorting must
        // still draw opaque first and additive last, independent of input order.
        vec![instance(2, 2), instance(1, 1)],
    )
    .expect("additive scene validates");
    let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
    let frame = renderer.render(&scene).expect("additive frame");
    let px = cs_acceptance::color_at(&frame, 16, 16);
    // Background 64/32/32 + additive 255/128/64 * alpha 0.5 = 191/96/64.
    for (channel, expected) in [191i32, 96, 64].into_iter().enumerate() {
        assert!(
            (px[channel] as i32 - expected).abs() <= 8,
            "additive channel {channel}: got {:?}, expected ~{expected} (source-alpha over would be near 159/80/64)",
            px
        );
    }
    assert_eq!(px[3], 255);
}

fn lightmap_scene(gray: u8) -> Scene3d {
    let mut m = material(1, [1.0, 1.0, 1.0, 1.0], Scene3dBlend::Alpha);
    m.lightmap = Some(Scene3dTexture {
        width: 4,
        height: 4,
        rgba: vec![gray; 4 * 4 * 4],
    });
    Scene3d::new(view(), vec![solid_quad()], vec![m], vec![instance(1, 1)])
        .expect("lightmap scene validates")
}

#[test]
fn cs7_lightmap_updates_are_incremental_and_geometry_stays_resident() {
    let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
    let first = lightmap_scene(64);
    let frame_a = renderer.render(&first).expect("first frame");
    let a = cs_acceptance::color_at(&frame_a, 16, 16);
    let s1 = renderer.resident_stats().expect("resident scene exists");
    assert_eq!(s1.geometry_uploads, 1);
    assert_eq!(s1.material_updates, 0);
    assert_eq!(s1.texture_uploads, 0);

    let second = lightmap_scene(192);
    let frame_b = renderer.render(&second).expect("second frame");
    let b = cs_acceptance::color_at(&frame_b, 16, 16);
    let s2 = renderer.resident_stats().expect("resident scene exists");
    assert_eq!(s2.geometry_uploads, 1, "geometry must not be re-uploaded");
    assert_eq!(s2.material_updates, 1, "one material updated in place");
    assert_eq!(s2.texture_uploads, 1, "only changed lightmap uploaded");
    assert_eq!(s2.lightmap_update_bytes, 4 * 4 * 4);
    assert_eq!(s2.texture_upload_bytes, 4 * 4 * 4);
    assert!(b[0] > a[0] + 50, "changed lightmap must brighten: {a:?} -> {b:?}");

    let frame_c = renderer.render(&second).expect("third frame unchanged");
    let s3 = renderer.resident_stats().expect("resident scene exists");
    assert_eq!(s3.geometry_uploads, 1);
    assert_eq!(s3.material_updates, 1, "identical lightmap is not re-uploaded");
    assert_eq!(s3.texture_uploads, 1);
    assert_eq!(cs_acceptance::color_at(&frame_c, 16, 16)[0], b[0]);
    assert_eq!(renderer.residency_stats().0, 1, "resident built once");
    assert!(renderer.residency_stats().1 >= 1);
}