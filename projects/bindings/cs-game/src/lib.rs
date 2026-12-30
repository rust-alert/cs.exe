//! CounterStrike 产品宿主库：供产品二进制与验收驱动共用同一套会话描述与渲染适配。
//!
//! 正式渲染映射在 `present`，桌面呈现宿主在 `launch`，构建身份在 `identity`。
//! 本 crate 不依赖 `sparkle-harness`。

use cs_scene::Scene;
use cs_runtime::SessionDescriptor;

pub mod identity;

#[cfg(feature = "dx12")]
pub mod present;

#[cfg(all(feature = "dx12", windows))]
pub mod launch;

/// 产品会话描述：`report`/`capture`/`launch`/验收驱动共用同一来源。
pub fn session_descriptor(scene: &Scene, width: u32, height: u32) -> SessionDescriptor {
    let content_identity = format!(
        "{}:{}:{}",
        scene.name, scene.asset_report.source_faces, scene.asset_report.renderable_meshes
    );
    SessionDescriptor::new(
        content_identity,
        scene.digest(),
        scene.spawn_eye,
        scene.spawn_yaw_rad,
        width,
        height,
    )
}

/// 会话描述的稳定 JSON 表达（与报告字段一致）。
pub fn descriptor_json(descriptor: &SessionDescriptor) -> String {
    format!(
        "{{\"content_identity\":\"{}\",\"scene_identity\":\"{}\",\"spawn_eye\":[{:.6},{:.6},{:.6}],\"spawn_yaw\":{:.6},\"spawn_pitch\":{:.6},\"fixed_hz\":{},\"max_steps_per_frame\":{},\"viewport\":[{},{}],\"initial_grab\":{},\"initial_paused\":{}}}",
        json_escape(&descriptor.content_identity),
        json_escape(&descriptor.scene_identity),
        descriptor.spawn_eye.x,
        descriptor.spawn_eye.y,
        descriptor.spawn_eye.z,
        descriptor.spawn_yaw_rad,
        descriptor.spawn_pitch_rad,
        descriptor.fixed_hz,
        descriptor.max_steps_per_frame,
        descriptor.viewport_width,
        descriptor.viewport_height,
        descriptor.initial_grab,
        descriptor.initial_paused
    )
}

/// JSON 字符串转义，供所有手写报告共享。
pub fn json_escape(value: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}
