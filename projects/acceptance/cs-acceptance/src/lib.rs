//! CounterStrike 正式三维 Harness 适配器与原创夹具。
//!
//! 本 crate 不复制渲染器：场景以 Sparkle `Scene3d` 描述，由 `sparkle-harness` 的标准
//! `Scenario` 驱动与真实 DX12 后端渲染。每个夹具都有独立的颜色、对象 ID 与深度预期。

use cs_types::Vec3;
use sparkle_harness::{
    Capabilities, FramePlan, HarnessError, Inspectors, OffscreenError, ProbeValue, Scenario,
    ScenarioSpec, Scene3d, Scene3dGeometry, Scene3dInstance, Scene3dMaterial, Scene3dTexture,
    Scene3dView, TestMode,
};
use sparkle_harness::scene3d::Scene3dBlend;
use sparkle_runtime::Runtime;

pub mod evidence;

/// 正式 Harness 适配器：同一份 `CsRuntime` 固定步时钟驱动三维场景。
pub struct CsHarnessScenario {
    spec: ScenarioSpec,
    scene: Scene3d,
    descriptor: cs_runtime::SessionDescriptor,
}

impl CsHarnessScenario {
    pub fn new(name: &str, frames: u64, scene: Scene3d) -> Self {
        Self::new_with_descriptor(
            name,
            frames,
            scene,
            cs_runtime::SessionDescriptor::new("harness", "scene3d", Vec3::ZERO, 0.0, 320, 180),
        )
    }

    pub fn new_with_descriptor(
        name: &str,
        frames: u64,
        scene: Scene3d,
        descriptor: cs_runtime::SessionDescriptor,
    ) -> Self {
        let mut spec = ScenarioSpec::new("counterstrike", name, TestMode::Offscreen);
        spec.plan = FramePlan::Steps(frames);
        Self { spec, scene, descriptor }
    }
}

impl Scenario for CsHarnessScenario {
    fn spec(&self) -> &ScenarioSpec {
        &self.spec
    }

    fn build(&self) -> Result<Runtime, HarnessError> {
        cs_runtime::build_runtime_from_descriptor(self.descriptor.clone())
            .map_err(|error| HarnessError::Runtime(error.to_string()))
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            offscreen: true,
            drawable: true,
            ..Capabilities::default()
        }
    }

    fn register_probes(&self, inspectors: &mut Inspectors) {
        inspectors.insert("eye_x", |world| {
            match world.resources.get::<cs_runtime::CsState>() {
                Some(state) => ProbeValue::Float(f64::from(state.eye[0])),
                None => ProbeValue::Absent,
            }
        });
        inspectors.insert("eye_y", |world| {
            match world.resources.get::<cs_runtime::CsState>() {
                Some(state) => ProbeValue::Float(f64::from(state.eye[1])),
                None => ProbeValue::Absent,
            }
        });
        inspectors.insert("eye_z", |world| {
            match world.resources.get::<cs_runtime::CsState>() {
                Some(state) => ProbeValue::Float(f64::from(state.eye[2])),
                None => ProbeValue::Absent,
            }
        });
        inspectors.insert("yaw", |world| {
            match world.resources.get::<cs_runtime::CsState>() {
                Some(state) => ProbeValue::Float(f64::from(state.yaw_rad)),
                None => ProbeValue::Absent,
            }
        });
        inspectors.insert("grab", |world| {
            match world.resources.get::<cs_runtime::CsState>() {
                Some(state) => ProbeValue::Bool(state.grab),
                None => ProbeValue::Absent,
            }
        });
        inspectors.insert("processed_steps", |world| {
            match world.resources.get::<cs_runtime::CsState>() {
                Some(state) => ProbeValue::Int(state.processed_steps as i64),
                None => ProbeValue::Absent,
            }
        });
    }

    fn offscreen_scene_3d(&self, _frame: u64) -> Result<Option<Scene3d>, HarnessError> {
        Ok(Some(self.scene.clone()))
    }
}

pub const HARNESS_CASES: [(&str, &str); 18] = [
    ("CS-H01", "坐标轴方向与屏幕区域"),
    ("CS-H02", "隐藏对象不参与绘制"),
    ("CS-H03", "棋盘格原始 UV 采样"),
    ("CS-H04", "不同调色板独立绑定"),
    ("CS-H05", "普通与遮罩透明策略"),
    ("CS-H06", "光照亮度差异"),
    ("CS-H07", "局部与世界变换"),
    ("CS-H08", "缺失纹理拒绝"),
    ("CS-H09", "空几何拒绝"),
    ("CS-H10", "重叠对象近者优先"),
    ("CS-H11", "深度排序与对象 ID"),
    ("CS-H12", "远对象在半遮挡区可见"),
    ("CS-H13", "对象 ID 逐像素归属"),
    ("CS-H14", "Alpha Cutoff 边界"),
    ("CS-H15", "纹理重复寻址（UV>1）"),
    ("CS-H16", "退出后重开状态隔离"),
    ("CS-H17", "连续启停三次资源归零"),
    ("CS-H18", "设备重建旧句柄失效"),
];

pub fn identity() -> [[f32; 4]; 4] {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

pub fn translate_scale(tx: f32, ty: f32, tz: f32, sx: f32, sy: f32) -> [[f32; 4]; 4] {
    [
        [sx, 0.0, 0.0, 0.0],
        [0.0, sy, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [tx, ty, tz, 1.0],
    ]
}

fn rect_geometry(
    id: u64,
    xmin: f32,
    xmax: f32,
    ymin: f32,
    ymax: f32,
    z: f32,
    u_max: f32,
) -> Scene3dGeometry {
    Scene3dGeometry {
        id,
        positions: vec![
            [xmin, ymax, z],
            [xmax, ymax, z],
            [xmax, ymin, z],
            [xmin, ymin, z],
        ],
        uvs: vec![[0.0, 0.0], [u_max, 0.0], [u_max, 1.0], [0.0, 1.0]],
        colors: Vec::new(),
        lightmap_uvs: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

fn full_quad(id: u64, z: f32, u_max: f32) -> Scene3dGeometry {
    rect_geometry(id, -1.0, 1.0, -1.0, 1.0, z, u_max)
}

fn left_half_quad(id: u64, z: f32) -> Scene3dGeometry {
    rect_geometry(id, -1.0, 0.0, -1.0, 1.0, z, 1.0)
}

fn solid_material(id: u64, rgba: [f32; 4]) -> Scene3dMaterial {
    Scene3dMaterial {
        id,
        rgba,
        texture: None,
        lightmap: None,
        alpha_cutoff: None,
        blend: Scene3dBlend::Alpha,
    }
}

fn texture_material(
    id: u64,
    texture: Scene3dTexture,
    alpha_cutoff: Option<f32>,
) -> Scene3dMaterial {
    Scene3dMaterial {
        id,
        rgba: [1.0, 1.0, 1.0, 1.0],
        texture: Some(texture),
        lightmap: None,
        alpha_cutoff,
        blend: Scene3dBlend::Alpha,
    }
}

fn texture(width: u32, height: u32, rgba: Vec<u8>) -> Scene3dTexture {
    Scene3dTexture {
        width,
        height,
        rgba,
    }
}

fn instance(
    object_id: u32,
    geometry: u64,
    material: u64,
    transform: [[f32; 4]; 4],
    visible: bool,
) -> Scene3dInstance {
    Scene3dInstance {
        object_id,
        geometry,
        material,
        transform,
        visible,
    }
}

fn view(width: u32, height: u32) -> Scene3dView {
    Scene3dView {
        width,
        height,
        clear_color: [0.0, 0.0, 0.0, 0.0],
        view_projection: identity(),
    }
}

pub fn identity_view() -> Scene3dView {
    view(16, 16)
}

pub fn scene(
    view: Scene3dView,
    geometries: Vec<Scene3dGeometry>,
    materials: Vec<Scene3dMaterial>,
    instances: Vec<Scene3dInstance>,
) -> Result<Scene3d, OffscreenError> {
    Scene3d::new(view, geometries, materials, instances)
}

fn single_solid(rgba: [f32; 4]) -> Scene3d {
    scene(
        view(64, 64),
        vec![full_quad(1, 0.2, 1.0)],
        vec![solid_material(1, rgba)],
        vec![instance(11, 1, 1, identity(), true)],
    )
    .expect("single solid scene")
}

pub fn axes() -> Scene3d {
    scene(
        view(96, 32),
        vec![
            rect_geometry(1, -1.0, -0.34, -1.0, 1.0, 0.2, 1.0),
            rect_geometry(2, -0.33, 0.33, -1.0, 1.0, 0.2, 1.0),
            rect_geometry(3, 0.34, 1.0, -1.0, 1.0, 0.2, 1.0),
        ],
        vec![
            solid_material(1, [1.0, 0.0, 0.0, 1.0]),
            solid_material(2, [0.0, 1.0, 0.0, 1.0]),
            solid_material(3, [0.0, 0.0, 1.0, 1.0]),
        ],
        vec![
            instance(1, 1, 1, identity(), true),
            instance(2, 2, 2, identity(), true),
            instance(3, 3, 3, identity(), true),
        ],
    )
    .expect("axes scene")
}

pub fn hidden_object() -> Scene3d {
    scene(
        view(32, 32),
        vec![full_quad(1, 0.2, 1.0), full_quad(2, 0.8, 1.0)],
        vec![
            solid_material(1, [1.0, 0.0, 0.0, 1.0]),
            solid_material(2, [0.0, 1.0, 0.0, 1.0]),
        ],
        vec![
            instance(50, 1, 1, identity(), false),
            instance(60, 2, 2, identity(), true),
        ],
    )
    .expect("hidden object scene")
}

pub fn checker() -> Scene3d {
    // 2x2 纹理：左上红、右上绿、左下蓝、右下黄。
    let rgba = vec![
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
    ];
    scene(
        view(64, 64),
        vec![full_quad(1, 0.2, 1.0)],
        vec![texture_material(1, texture(2, 2, rgba), None)],
        vec![instance(77, 1, 1, identity(), true)],
    )
    .expect("checker scene")
}

pub fn two_palettes() -> Scene3d {
    scene(
        view(64, 32),
        vec![
            left_half_quad(1, 0.2),
            rect_geometry(2, 0.0, 1.0, -1.0, 1.0, 0.2, 1.0),
        ],
        vec![
            texture_material(1, texture(1, 1, vec![255, 0, 0, 255]), None),
            texture_material(2, texture(1, 1, vec![0, 0, 255, 255]), None),
        ],
        vec![
            instance(101, 1, 1, identity(), true),
            instance(102, 2, 2, identity(), true),
        ],
    )
    .expect("two palette scene")
}

/// 左半 alpha=255 可见、右半 alpha=0 透明。`cutoff=None` 为普通纹理，`Some(0.5)` 为遮罩纹理。
pub fn mask_scene(cutoff: Option<f32>) -> Scene3d {
    let rgba = vec![255, 0, 0, 255, 255, 255, 255, 0];
    scene(
        view(64, 32),
        vec![full_quad(1, 0.2, 1.0)],
        vec![texture_material(1, texture(2, 1, rgba), cutoff)],
        vec![instance(201, 1, 1, identity(), true)],
    )
    .expect("mask scene")
}

pub fn light_difference() -> Scene3d {
    scene(
        view(64, 32),
        vec![
            left_half_quad(1, 0.2),
            rect_geometry(2, 0.0, 1.0, -1.0, 1.0, 0.2, 1.0),
        ],
        vec![
            texture_material(1, texture(1, 1, vec![255, 255, 255, 255]), None),
            Scene3dMaterial {
                id: 2,
                rgba: [0.25, 0.25, 0.25, 1.0],
                texture: Some(texture(1, 1, vec![255, 255, 255, 255])),
                lightmap: None,
                alpha_cutoff: None,
                blend: Scene3dBlend::Alpha,
            },
        ],
        vec![
            instance(301, 1, 1, identity(), true),
            instance(302, 2, 2, identity(), true),
        ],
    )
    .expect("light scene")
}

pub fn local_transform() -> Scene3d {
    scene(
        view(64, 64),
        vec![full_quad(1, 0.0, 1.0)],
        vec![solid_material(1, [0.0, 1.0, 0.0, 1.0])],
        vec![instance(
            401,
            1,
            1,
            translate_scale(-0.5, -0.5, 0.2, 0.5, 0.5),
            true,
        )],
    )
    .expect("transform scene")
}

pub fn overlap(near_first: bool) -> Scene3d {
    let geoms = vec![full_quad(1, 0.2, 1.0), full_quad(2, 0.8, 1.0)];
    let mats = vec![
        solid_material(1, [1.0, 0.0, 0.0, 1.0]),
        solid_material(2, [0.0, 1.0, 0.0, 1.0]),
    ];
    let mut instances = vec![
        instance(501, 1, 1, identity(), true),
        instance(502, 2, 2, identity(), true),
    ];
    if !near_first {
        instances.reverse();
    }
    scene(view(32, 32), geoms, mats, instances).expect("overlap scene")
}

pub fn partial_occlusion() -> Scene3d {
    scene(
        view(64, 32),
        vec![full_quad(1, 0.8, 1.0), left_half_quad(2, 0.2)],
        vec![
            solid_material(1, [0.0, 1.0, 0.0, 1.0]),
            solid_material(2, [1.0, 0.0, 0.0, 1.0]),
        ],
        vec![
            instance(601, 1, 1, identity(), true),
            instance(602, 2, 2, identity(), true),
        ],
    )
    .expect("partial occlusion scene")
}

/// 左半 alpha=0.4 被 cutoff 丢弃，右半 alpha=0.6 保留。
pub fn alpha_boundary() -> Scene3d {
    let rgba = vec![255, 0, 0, 102, 0, 255, 0, 153];
    scene(
        view(64, 32),
        vec![full_quad(1, 0.2, 1.0)],
        vec![texture_material(1, texture(2, 1, rgba), Some(0.5))],
        vec![instance(701, 1, 1, identity(), true)],
    )
    .expect("alpha boundary scene")
}

/// UV 横跨 0..2，重复寻址下四个四分区依次为 红、绿、红、绿。
pub fn repeat_uv() -> Scene3d {
    let rgba = vec![255, 0, 0, 255, 0, 255, 0, 255];
    scene(
        view(64, 32),
        vec![full_quad(1, 0.2, 2.0)],
        vec![texture_material(1, texture(2, 1, rgba), None)],
        vec![instance(801, 1, 1, identity(), true)],
    )
    .expect("repeat uv scene")
}

pub fn invalid_missing_texture() -> Result<Scene3d, OffscreenError> {
    scene(
        view(16, 16),
        vec![full_quad(1, 0.2, 1.0)],
        vec![texture_material(
            1,
            Scene3dTexture {
                width: 2,
                height: 2,
                rgba: vec![0; 3],
            },
            None,
        )],
        vec![instance(1, 1, 1, identity(), true)],
    )
}

pub fn invalid_empty_geometry() -> Result<Scene3d, OffscreenError> {
    scene(
        view(16, 16),
        Vec::new(),
        vec![solid_material(1, [1.0, 1.0, 1.0, 1.0])],
        vec![instance(1, 1, 1, identity(), true)],
    )
}

/// 供 GPU 断言使用的像素读取。
pub fn color_at(frame: &sparkle_harness::Scene3dFrame, x: u32, y: u32) -> [u8; 4] {
    let i = (y as usize * frame.width as usize + x as usize) * 4;
    [
        frame.color[i],
        frame.color[i + 1],
        frame.color[i + 2],
        frame.color[i + 3],
    ]
}

pub fn id_at(frame: &sparkle_harness::Scene3dFrame, x: u32, y: u32) -> u32 {
    frame.object_ids[y as usize * frame.width as usize + x as usize]
}

pub fn depth_at(frame: &sparkle_harness::Scene3dFrame, x: u32, y: u32) -> f32 {
    frame.depth[y as usize * frame.width as usize + x as usize]
}

/// 自定义亮度的 solid 场景，供需要均匀区域的颜色断言使用。
pub fn bright_solid() -> Scene3d {
    single_solid([0.8, 0.4, 0.2, 1.0])
}
