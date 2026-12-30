#![cfg(feature = "dx12")]

use sparkle_harness::{
    Dx12Scene3dRenderer, Scene3d, Scene3dBlend, Scene3dGeometry, Scene3dMaterial,
    Scene3dInstance, Scene3dRenderer, Scene3dSky, Scene3dTexture, Scene3dView,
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

fn sky_colors() -> Scene3dSky {
    Scene3dSky {
        positive_x: [1.0, 0.0, 0.0, 1.0],
        negative_x: [0.0, 0.5, 0.5, 1.0],
        positive_y: [0.0, 1.0, 0.0, 1.0],
        negative_y: [0.5, 0.0, 0.5, 1.0],
        positive_z: [0.0, 0.0, 1.0, 1.0],
        negative_z: [1.0, 1.0, 0.0, 1.0],
        atlas: None,
    }
}

fn sky_scene(view_projection: [[f32; 4]; 4]) -> Scene3d {
    let mut v = view();
    v.view_projection = view_projection;
    let mut g = solid_quad();
    g.positions = vec![[0.9, 0.9, 0.5], [0.8, 0.9, 0.5], [0.9, 0.8, 0.5]];
    g.uvs = Vec::new();
    g.lightmap_uvs = Vec::new();
    g.indices = vec![0, 1, 2];
    let mut m = material(1, [0.0, 0.0, 0.0, 1.0], Scene3dBlend::Alpha);
    m.lightmap = None;
    Scene3d::new(v, vec![g], vec![m], vec![instance(9, 1)])
        .expect("sky fixture validates")
        .with_sky(sky_colors())
        .expect("sky colours validate")
}

#[test]
fn cs7_six_direction_sky_rotates_with_camera_has_no_translation_parallax_and_keeps_id_depth_clear() {
    let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
    let forward = sky_scene([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);
    let frame = renderer.render(&forward).expect("identity sky frame");
    let corner = cs_acceptance::color_at(&frame, 4, 4);
    assert!(corner[2] > 230 && corner[0] < 20 && corner[1] < 20, "+Z sky should be blue, got {corner:?}");
    assert_eq!(cs_acceptance::id_at(&frame, 4, 4), 0, "sky must not write object id");
    assert!(
        (cs_acceptance::depth_at(&frame, 4, 4) - 1.0).abs() < 1e-6,
        "sky must not write depth: {}",
        cs_acceptance::depth_at(&frame, 4, 4)
    );

    // Rotate 90 degrees around Y: row-vector +Z maps to +X, so sky centre turns red.
    let rotated = sky_scene([
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);
    let frame_r = renderer.render(&rotated).expect("rotated sky frame");
    let corner_r = cs_acceptance::color_at(&frame_r, 4, 4);
    assert!(corner_r[0] > 230 && corner_r[2] < 20, "rotated sky should be +X red, got {corner_r:?}");

    // Camera translation only: same rotation plus non-zero translation row.
    let translated = sky_scene([
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0, 0.0],
        [50.0, -30.0, 120.0, 1.0],
    ]);
    let frame_t = renderer.render(&translated).expect("translated sky frame");
    let corner_t = cs_acceptance::color_at(&frame_t, 4, 4);
    assert_eq!(corner_t, corner_r, "translation must not change sky direction or cause parallax");
}

fn sky_atlas_fixture() -> Scene3dTexture {
    let face = 8u32;
    let colors: [[u8; 4]; 6] = [
        [255, 0, 0, 255],     // +X
        [0, 255, 0, 255],     // -X
        [0, 0, 255, 255],     // +Y
        [255, 255, 0, 255],   // -Y
        [255, 0, 255, 255],   // +Z
        [0, 255, 255, 255],   // -Z
    ];
    let width = face * 6;
    let mut rgba = Vec::with_capacity((width * face * 4) as usize);
    for _y in 0..face {
        for color in colors {
            for _x in 0..face {
                rgba.extend_from_slice(&color);
            }
        }
    }
    Scene3dTexture { width, height: face, rgba }
}

#[test]
fn cs7_six_face_sky_atlas_samples_direction_tiles_and_rejects_bad_shape() {
    let mut renderer = Dx12Scene3dRenderer::new().expect("DX12 renderer");
    let mut scene = sky_scene([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);
    scene.sky.as_mut().unwrap().atlas = Some(sky_atlas_fixture());
    let frame = renderer.render(&scene).expect("atlas sky frame");
    let center = cs_acceptance::color_at(&frame, 16, 16);
    assert!(center[0] > 230 && center[2] > 230 && center[1] < 20, "+Z atlas tile must be magenta, got {center:?}");

    let rotated = sky_scene([
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]).with_sky(Scene3dSky {
        positive_x: [0.0; 4],
        negative_x: [0.0; 4],
        positive_y: [0.0; 4],
        negative_y: [0.0; 4],
        positive_z: [0.0; 4],
        negative_z: [0.0; 4],
        atlas: Some(sky_atlas_fixture()),
    }).expect("valid rotated atlas sky");
    let frame_r = renderer.render(&rotated).expect("rotated atlas sky frame");
    let center_r = cs_acceptance::color_at(&frame_r, 16, 16);
    assert!(center_r[0] > 230 && center_r[1] < 20 && center_r[2] < 20, "+X atlas tile must be red, got {center_r:?}");

    let bad = Scene3dSky {
        positive_x: [0.0; 4],
        negative_x: [0.0; 4],
        positive_y: [0.0; 4],
        negative_y: [0.0; 4],
        positive_z: [0.0; 4],
        negative_z: [0.0; 4],
        atlas: Some(Scene3dTexture { width: 6, height: 2, rgba: vec![0; 6 * 2 * 4] }),
    };
    assert!(Scene3d::new(view(), vec![solid_quad()], vec![material(1, [0.0; 4], Scene3dBlend::Alpha)], vec![instance(1, 1)])
        .and_then(|scene| scene.with_sky(bad))
        .is_err(), "non-6:1 sky atlas must be rejected");
}