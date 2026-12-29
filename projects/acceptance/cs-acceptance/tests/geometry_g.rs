use cs_scene::{AssetId, DeviceEpoch, ResourceError, ResourceTable};
use cs_types::Vec3;
use sparkle_harness::{OffscreenError, Scene3d};

/// G01–G10 回归映射（部分条目由对应层测试与 GPU 用例覆盖）：
/// G01 坐标轴 → 本文件 + `h01_axes`；G02 正反绕序 → `cs-assets::bsp::g02`；
/// G03 棋盘格平铺 → GPU `h03`/`h15` 与 `cs-assets::bsp::uv_is_not_wrapped_at_vertices`；
/// G04 不同调色板 → `palette.rs` 两测试 + GPU `h04`；
/// G05 普通/遮罩透明 → `palette.rs` + GPU `h05`/`h14`；
/// G06 光照差异 → `cs-assets::bsp::g06` + GPU `h06`；
/// G07 局部/世界变换 → 本文件 + GPU `h07`；G08 缺纹理 → 本文件 + GPU `h08`；
/// G09 空几何 → 本文件 + GPU `h09`；G10 重叠对象/对象 ID → 本文件 + GPU `h10`/`h11`。

#[test]
fn g01_axis_basis_is_right_handed_without_negative_counterexample() {
    let x = Vec3::new(1.0, 0.0, 0.0);
    let y = Vec3::new(0.0, 1.0, 0.0);
    let z = x.cross(y);
    assert_eq!(z.to_array(), [0.0, 0.0, 1.0]);
    assert_ne!(
        z,
        Vec3::new(0.0, 0.0, -1.0),
        "failure counterexample: mirrored Z axis"
    );
}

#[test]
fn g07_transform_matrix_is_row_vector_translate_and_scale() {
    let m = cs_acceptance::translate_scale(-0.5, -0.5, 0.2, 0.5, 0.5);
    let p = [1.0f32, 1.0, 0.0, 1.0];
    let x = p[0] * m[0][0] + p[1] * m[1][0] + p[2] * m[2][0] + p[3] * m[3][0];
    let y = p[0] * m[0][1] + p[1] * m[1][1] + p[2] * m[2][1] + p[3] * m[3][1];
    let z = p[0] * m[0][2] + p[1] * m[1][2] + p[2] * m[2][2] + p[3] * m[3][2];
    assert!((x - 0.0).abs() < 1e-6);
    assert!((y - 0.0).abs() < 1e-6);
    assert!((z - 0.2).abs() < 1e-6);
    assert_ne!(x, 1.0, "failure counterexample: untransformed corner");
}

#[test]
fn g08_g09_missing_texture_and_empty_geometry_are_explicit_errors() {
    assert!(matches!(
        cs_acceptance::invalid_missing_texture(),
        Err(OffscreenError::InvalidScene(_))
    ));
    assert!(matches!(
        cs_acceptance::invalid_empty_geometry(),
        Err(OffscreenError::InvalidScene(_))
    ));
    assert!(
        Scene3d::new(
            cs_acceptance::identity_view(),
            Vec::new(),
            Vec::new(),
            Vec::new()
        )
        .is_err(),
        "failure counterexample: empty scene must never validate"
    );
}

#[test]
fn g10_resource_handle_identity_is_not_array_index_after_rebuild() {
    let mut table = ResourceTable::new(DeviceEpoch(1));
    let first = table
        .acquire(AssetId(42), 1, DeviceEpoch(1), Ok(4))
        .expect("upload");
    table.rebuild_device(DeviceEpoch(2)).expect("rebuild");
    assert!(matches!(
        table.lookup(first),
        Err(ResourceError::StaleDevice { .. })
    ));
    let second = table
        .acquire(AssetId(42), 1, DeviceEpoch(2), Ok(4))
        .expect("upload");
    assert_ne!(
        first, second,
        "failure counterexample: stale handle reused after device rebuild"
    );
}
