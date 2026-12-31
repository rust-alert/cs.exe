//! CounterStrike 产品运行时。
//!
//! 权威相机与生命周期状态保存在 Sparkle Runtime 的 `World` 资源中，由固定步系统推进。
//! 桌面宿主和无头验收只负责投递输入、请求帧和消费只读快照，不另写时钟或状态机。

use std::fmt::Write as _;

use cs_types::Vec3;
use sparkle_ecs::World;
use sparkle_runtime::{
    FrameReport, InputEventKind, InputSnapshot, KeyCode, Runtime, RuntimeCommand, RuntimeError,
    RuntimeStatus, StepContext,
};

pub use sparkle_runtime::{KEY_ENTER, KEY_ESCAPE, KEY_SPACE};

pub const KEY_TAB: KeyCode = 9;
pub const KEY_W: KeyCode = 87;
pub const KEY_A: KeyCode = 65;
pub const KEY_S: KeyCode = 83;
pub const KEY_D: KeyCode = 68;
pub const KEY_R: KeyCode = 82;
pub const KEY_LSHIFT: KeyCode = 160;
pub const KEY_LCTRL: KeyCode = 162;
pub const KEY_UP: KeyCode = 38;
pub const KEY_DOWN: KeyCode = 40;
pub const KEY_LEFT: KeyCode = 37;
pub const KEY_RIGHT: KeyCode = 39;

/// 唯一会话描述：内容/场景身份、出生位姿、时钟、视口与初始输入。
#[derive(Debug, Clone, PartialEq)]
pub struct SessionDescriptor {
    pub content_identity: String,
    pub scene_identity: String,
    pub spawn_eye: Vec3,
    pub spawn_yaw_rad: f32,
    pub spawn_pitch_rad: f32,
    pub fixed_hz: u32,
    pub max_steps_per_frame: u32,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub initial_grab: bool,
    pub initial_paused: bool,
    pub initial_input: Vec<(u64, InputEventKind)>,
}

impl SessionDescriptor {
    pub fn new(
        content_identity: impl Into<String>,
        scene_identity: impl Into<String>,
        spawn_eye: Vec3,
        spawn_yaw_rad: f32,
        viewport_width: u32,
        viewport_height: u32,
    ) -> Self {
        Self {
            content_identity: content_identity.into(),
            scene_identity: scene_identity.into(),
            spawn_eye,
            spawn_yaw_rad,
            spawn_pitch_rad: 0.0,
            fixed_hz: 60,
            max_steps_per_frame: 8,
            viewport_width,
            viewport_height,
            initial_grab: false,
            initial_paused: false,
            initial_input: Vec::new(),
        }
    }

    pub fn with_pitch(mut self, pitch_rad: f32) -> Self {
        self.spawn_pitch_rad = pitch_rad;
        self
    }

    pub fn with_initial_grab(mut self, grab: bool) -> Self {
        self.initial_grab = grab;
        self
    }

    pub fn with_initial_paused(mut self, paused: bool) -> Self {
        self.initial_paused = paused;
        self
    }

    pub fn with_initial_input(mut self, input: Vec<(u64, InputEventKind)>) -> Self {
        self.initial_input = input;
        self
    }

    pub fn validate(&self) -> Result<(), RuntimeError> {
        if self.content_identity.is_empty() || self.scene_identity.is_empty() {
            return Err(RuntimeError::Failed(
                "session descriptor requires content and scene identity".into(),
            ));
        }
        if self.fixed_hz != 60 {
            return Err(RuntimeError::Failed(format!(
                "session descriptor requires 60 Hz fixed steps, got {}",
                self.fixed_hz
            )));
        }
        if self.max_steps_per_frame == 0 {
            return Err(RuntimeError::Failed(
                "session descriptor max_steps_per_frame must be non-zero".into(),
            ));
        }
        if self.viewport_width == 0 || self.viewport_height == 0 {
            return Err(RuntimeError::Failed(
                "session descriptor viewport must be non-zero".into(),
            ));
        }
        if !self.spawn_eye.to_array().iter().all(|v| v.is_finite())
            || !self.spawn_yaw_rad.is_finite()
            || !self.spawn_pitch_rad.is_finite()
        {
            return Err(RuntimeError::Failed(
                "session descriptor spawn pose must be finite".into(),
            ));
        }
        Ok(())
    }
}

/// 相机呈现快照。
#[derive(Debug, Clone, PartialEq)]
pub struct CameraSnapshot {
    pub eye: Vec3,
    pub yaw_rad: f32,
    pub pitch_rad: f32,
}

/// 呈现视口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

/// 实例状态：可见性与变换属于对象实例，不属于模型资源定义。
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectPresentationState {
    pub id: cs_scene::SceneObjectId,
    pub render_object_id: u32,
    pub visible: bool,
    pub transform: cs_scene::Transform,
}

/// 材质使用修订。
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialPresentationRevision {
    pub object_id: cs_scene::SceneObjectId,
    pub render_object_id: u32,
    pub material: cs_types::MaterialKind,
    pub opacity: f32,
    pub revision: u64,
    pub texture_asset: Option<u64>,
}

/// 唯一呈现求值快照：一次读取当前已提交权威状态，桌面、capture、G2 与诊断读回都消费它。
#[derive(Debug, Clone, PartialEq)]
pub struct PresentationSnapshot {
    pub content_identity: String,
    pub scene_identity: String,
    pub committed_step: u64,
    pub light_step: u64,
    pub camera: CameraSnapshot,
    pub viewport: Viewport,
    pub object_states: Vec<ObjectPresentationState>,
    pub material_revisions: Vec<MaterialPresentationRevision>,
    pub scene_revision: u64,
}

impl PresentationSnapshot {
    pub fn with_viewport(mut self, width: u32, height: u32) -> Self {
        if width > 0 && height > 0 {
            self.viewport = Viewport { width, height };
        }
        self
    }

    /// 快照身份摘要；包含步数、整数照明步、相机、视口、对象状态、材质修订与场景修订。
    pub fn digest(&self) -> String {
        let mut hash = 0xcbf29ce484222325u64;
        let mut feed = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
        };
        feed(self.content_identity.as_bytes());
        feed(&[0]);
        feed(self.scene_identity.as_bytes());
        feed(&self.committed_step.to_le_bytes());
        feed(&self.light_step.to_le_bytes());
        for value in [self.camera.eye.x, self.camera.eye.y, self.camera.eye.z, self.camera.yaw_rad, self.camera.pitch_rad] {
            feed(&value.to_bits().to_le_bytes());
        }
        feed(&self.viewport.width.to_le_bytes());
        feed(&self.viewport.height.to_le_bytes());
        feed(&self.scene_revision.to_le_bytes());
        for state in &self.object_states {
            feed(&state.id.0.to_le_bytes());
            feed(&state.render_object_id.to_le_bytes());
            feed(&[state.visible as u8]);
            feed(&state.transform.translation[0].to_bits().to_le_bytes());
            feed(&state.transform.translation[1].to_bits().to_le_bytes());
            feed(&state.transform.translation[2].to_bits().to_le_bytes());
            feed(&state.transform.rotation_y_rad.to_bits().to_le_bytes());
            for scale in state.transform.scale {
                feed(&scale.to_bits().to_le_bytes());
            }
        }
        for material in &self.material_revisions {
            feed(&material.object_id.0.to_le_bytes());
            feed(&material.render_object_id.to_le_bytes());
            feed(material.material.as_str().as_bytes());
            feed(&material.opacity.to_bits().to_le_bytes());
            feed(&material.revision.to_le_bytes());
            feed(&material.texture_asset.unwrap_or(u64::MAX).to_le_bytes());
        }
        format!("{hash:016x}")
    }

    /// 呈现快照报告对象；步数、照明步与相机均来自实际消费快照。
    pub fn json(&self) -> String {
        let states = self
            .object_states
            .iter()
            .map(|state| {
                format!(
                    "{{\"id\":\"{:016x}\",\"render_object_id\":{},\"visible\":{},\"transform\":{{\"translation\":[{:.6},{:.6},{:.6}],\"rotation_y_rad\":{:.6},\"scale\":[{:.6},{:.6},{:.6}]}}}}",
                    state.id.0,
                    state.render_object_id,
                    state.visible,
                    state.transform.translation[0],
                    state.transform.translation[1],
                    state.transform.translation[2],
                    state.transform.rotation_y_rad,
                    state.transform.scale[0],
                    state.transform.scale[1],
                    state.transform.scale[2]
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let materials = self
            .material_revisions
            .iter()
            .map(|material| {
                format!(
                    "{{\"object_id\":\"{:016x}\",\"render_object_id\":{},\"material\":\"{}\",\"opacity\":{:.6},\"revision\":{},\"texture_asset\":{}}}",
                    material.object_id.0,
                    material.render_object_id,
                    material.material.as_str(),
                    material.opacity,
                    material.revision,
                    material
                        .texture_asset
                        .map(|value| format!("\"{value:016x}\""))
                        .unwrap_or_else(|| "null".to_string())
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"digest\":\"{}\",\"content_identity\":\"{}\",\"scene_identity\":\"{}\",\"committed_step\":{},\"light_step\":{},\"camera\":{{\"eye\":[{:.6},{:.6},{:.6}],\"yaw\":{:.6},\"pitch\":{:.6}}},\"viewport\":{{\"width\":{},\"height\":{}}},\"scene_revision\":\"{:016x}\",\"object_states\":[{}],\"material_revisions\":[{}]}}",
            self.digest(),
            json_escape(&self.content_identity),
            json_escape(&self.scene_identity),
            self.committed_step,
            self.light_step,
            self.camera.eye.x,
            self.camera.eye.y,
            self.camera.eye.z,
            self.camera.yaw_rad,
            self.camera.pitch_rad,
            self.viewport.width,
            self.viewport.height,
            self.scene_revision,
            states,
            materials
        )
    }
}

fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// 权威照明时刻：由逻辑步推导，6 步 = 0.1 秒，不读取墙钟。
pub const LIGHT_STEPS_PER_TICK: u64 = 6;

pub fn light_step_for_logical_step(step: u64) -> u64 {
    step / LIGHT_STEPS_PER_TICK
}

/// 相机与生命周期权威状态。
#[derive(Debug, Clone, PartialEq)]
pub struct CsState {
    pub spawn_eye: [f32; 3],
    pub spawn_yaw_rad: f32,
    pub spawn_pitch_rad: f32,
    pub eye: [f32; 3],
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub grab: bool,
    pub paused: bool,
    pub exit_requested: bool,
    pub input_capture_events: u64,
    pub processed_steps: u64,
    /// 最近一次权威指针位置；未抓取时也随输入更新。
    pub pointer: Option<[f32; 2]>,
}

impl CsState {
    pub fn new(spawn_eye: Vec3) -> Self {
        Self {
            spawn_eye: spawn_eye.to_array(),
            spawn_yaw_rad: 0.0,
            spawn_pitch_rad: 0.0,
            eye: spawn_eye.to_array(),
            yaw_rad: 0.0,
            pitch_rad: 0.0,
            grab: false,
            paused: false,
            exit_requested: false,
            input_capture_events: 0,
            processed_steps: 0,
            pointer: None,
        }
    }

    pub fn light_step(&self) -> u64 {
        light_step_for_logical_step(self.processed_steps)
    }

    pub fn light_time_seconds(&self) -> f32 {
        self.light_step() as f32 * 0.1
    }

    pub fn eye(&self) -> Vec3 {
        Vec3::from_array(self.eye)
    }

    pub fn forward(&self) -> Vec3 {
        let cp = self.pitch_rad.cos();
        Vec3::new(
            cp * self.yaw_rad.sin(),
            self.pitch_rad.sin(),
            cp * self.yaw_rad.cos(),
        )
        .normalized()
    }

    pub fn right(&self) -> Vec3 {
        self.forward().cross(Vec3::new(0.0, 1.0, 0.0)).normalized()
    }

    /// 精确位模式的权威摘要；十进制展示不参与相等判定。
    pub fn digest(&self) -> String {
        format!(
            "v2 eye=[{:08x},{:08x},{:08x}] yaw={:08x} pitch={:08x} spawn_eye=[{:08x},{:08x},{:08x}] spawn_yaw={:08x} spawn_pitch={:08x} grab={} paused={} exit={} captures={} steps={} pointer={} light_step={}",
            self.eye[0].to_bits(),
            self.eye[1].to_bits(),
            self.eye[2].to_bits(),
            self.yaw_rad.to_bits(),
            self.pitch_rad.to_bits(),
            self.spawn_eye[0].to_bits(),
            self.spawn_eye[1].to_bits(),
            self.spawn_eye[2].to_bits(),
            self.spawn_yaw_rad.to_bits(),
            self.spawn_pitch_rad.to_bits(),
            self.grab,
            self.paused,
            self.exit_requested,
            self.input_capture_events,
            self.processed_steps,
            match self.pointer {
                Some([x, y]) => format!("[{:08x},{:08x}]", x.to_bits(), y.to_bits()),
                None => "none".to_string(),
            },
            self.light_step()
        )
    }

    fn advance(&mut self, input: &InputSnapshot, step: u64) {
        self.processed_steps = self.processed_steps.max(step);
        if input.pressed.contains(&KEY_ESCAPE) {
            self.exit_requested = true;
        }
        if input.pressed.contains(&KEY_TAB) || input.pointer_down.contains(&0) {
            self.grab = !self.grab;
            if self.grab {
                self.pointer = Some([input.pointer_x, input.pointer_y]);
            }
            self.input_capture_events += 1;
        }
        if input.pressed.contains(&KEY_R) {
            self.eye = self.spawn_eye;
            self.yaw_rad = self.spawn_yaw_rad;
            self.pitch_rad = self.spawn_pitch_rad;
        }
        let pointer_delta = match self.pointer {
            Some([px, py]) if self.grab => {
                let d = (input.pointer_x - px, input.pointer_y - py);
                self.pointer = Some([input.pointer_x, input.pointer_y]);
                d
            }
            _ => {
                self.pointer = Some([input.pointer_x, input.pointer_y]);
                (0.0, 0.0)
            }
        };
        if self.grab {
            self.yaw_rad += pointer_delta.0 * 0.0022;
            self.pitch_rad = (self.pitch_rad - pointer_delta.1 * 0.0022).clamp(-1.5, 1.5);
            if input.held.contains(&KEY_LEFT) {
                self.yaw_rad -= 0.035;
            }
            if input.held.contains(&KEY_RIGHT) {
                self.yaw_rad += 0.035;
            }
            if input.held.contains(&KEY_UP) {
                self.pitch_rad = (self.pitch_rad + 0.025).clamp(-1.5, 1.5);
            }
            if input.held.contains(&KEY_DOWN) {
                self.pitch_rad = (self.pitch_rad - 0.025).clamp(-1.5, 1.5);
            }
            let speed = if input.held.contains(&KEY_LSHIFT) {
                12.0
            } else {
                4.5
            };
            let mut wish = Vec3::ZERO;
            if input.held.contains(&KEY_W) {
                wish = wish.add(self.forward());
            }
            if input.held.contains(&KEY_S) {
                wish = wish.sub(self.forward());
            }
            if input.held.contains(&KEY_A) {
                wish = wish.sub(self.right());
            }
            if input.held.contains(&KEY_D) {
                wish = wish.add(self.right());
            }
            if input.held.contains(&KEY_SPACE) {
                wish = wish.add(Vec3::new(0.0, 1.0, 0.0));
            }
            if input.held.contains(&KEY_LCTRL) {
                wish = wish.sub(Vec3::new(0.0, 1.0, 0.0));
            }
            if wish.length() > 1e-4 {
                let inv_hz = 1.0 / 60.0;
                let delta = wish.normalized().scale(speed * inv_hz);
                self.eye[0] += delta.x;
                self.eye[1] += delta.y;
                self.eye[2] += delta.z;
            }
        }
    }
}

/// 消费 Sparkle Runtime 的 CounterStrike 产品运行时。
pub struct CsRuntime {
    runtime: Runtime,
    descriptor: SessionDescriptor,
}

impl CsRuntime {
    pub fn new(spawn_eye: Vec3) -> Result<Self, RuntimeError> {
        Self::new_with_yaw(spawn_eye, 0.0)
    }

    /// 以地图出生朝向创建兼容入口；正式四个宿主入口使用 `from_descriptor`。
    pub fn new_with_yaw(spawn_eye: Vec3, spawn_yaw_rad: f32) -> Result<Self, RuntimeError> {
        Self::from_descriptor(SessionDescriptor::new(
            "counterstrike",
            "anonymous-scene",
            spawn_eye,
            spawn_yaw_rad,
            1280,
            720,
        ))
    }

    pub fn from_descriptor(descriptor: SessionDescriptor) -> Result<Self, RuntimeError> {
        descriptor.validate()?;
        let mut runtime = Runtime::with_clock(descriptor.fixed_hz, descriptor.max_steps_per_frame)
            .map_err(RuntimeError::Clock)?;
        let mut state = CsState::new(descriptor.spawn_eye);
        state.spawn_yaw_rad = descriptor.spawn_yaw_rad;
        state.spawn_pitch_rad = descriptor.spawn_pitch_rad;
        state.yaw_rad = descriptor.spawn_yaw_rad;
        state.pitch_rad = descriptor.spawn_pitch_rad;
        state.grab = descriptor.initial_grab;
        state.paused = descriptor.initial_paused;
        runtime.world_mut().resources.insert(state);
        runtime.add_system_fn("cs.authority", |world: &mut World| advance_authority(world));
        for (step, kind) in &descriptor.initial_input {
            runtime.push_input_at_step(*step, kind.clone())?;
        }
        Ok(Self { runtime, descriptor })
    }

    pub fn descriptor(&self) -> &SessionDescriptor {
        &self.descriptor
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut Runtime {
        &mut self.runtime
    }

    pub fn set_paused(&mut self, paused: bool) {
        if let Some(state) = self.runtime.world_mut().resources.get_mut::<CsState>() {
            state.paused = paused;
        }
    }

    /// 失焦时释放鼠标抓取与指针状态；已按住的键由宿主补发释放事件。
    pub fn release_focus(&mut self) {
        if let Some(state) = self.runtime.world_mut().resources.get_mut::<CsState>() {
            state.grab = false;
            state.pointer = None;
        }
    }

    pub fn paused(&self) -> bool {
        self.state().is_some_and(|state| state.paused)
    }

    /// 当前逻辑步对应的照明 tick；不依赖任何墙钟或 GPU 负载。
    pub fn light_step(&self) -> u64 {
        self.state().map(CsState::light_step).unwrap_or(0)
    }

    pub fn light_time_seconds(&self) -> f32 {
        self.state().map(CsState::light_time_seconds).unwrap_or(0.0)
    }

    pub fn state(&self) -> Option<&CsState> {
        self.runtime.world().resources.get::<CsState>()
    }

    pub fn queue_input(&mut self, step: u64, kind: InputEventKind) -> Result<u64, RuntimeError> {
        self.runtime.push_input_at_step(step, kind)
    }

    pub fn queue_key(
        &mut self,
        step: u64,
        code: KeyCode,
        pressed: bool,
    ) -> Result<u64, RuntimeError> {
        self.queue_input(step, InputEventKind::Key { code, pressed })
    }

    pub fn queue_pointer(&mut self, step: u64, x: f32, y: f32) -> Result<u64, RuntimeError> {
        self.queue_input(step, InputEventKind::PointerMove { x, y })
    }

    pub fn run_frame(&mut self, dt_nanos: u64) -> Result<FrameReport, RuntimeError> {
        if self.paused() {
            // Paused authority freezes logical steps, lighting and camera; the visual frame still advances.
            return self.runtime.frame(0);
        }
        self.runtime.frame(dt_nanos)
    }

    pub fn run_fixed_steps(&mut self, steps: u32) -> Result<(), RuntimeError> {
        for _ in 0..steps {
            self.run_frame(16_666_667)?;
        }
        Ok(())
    }

    pub fn steps_committed(&self) -> u64 {
        self.runtime.counters().steps_committed
    }

    pub fn is_exited(&self) -> bool {
        matches!(self.runtime.status(), RuntimeStatus::Exited { .. })
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.runtime.exit_code()
    }

    pub fn digest(&self) -> String {
        self.state()
            .map(CsState::digest)
            .unwrap_or_else(|| "missing-state".to_string())
    }

    /// 以指定显示刷新率组织视觉帧，覆盖 10 秒逻辑时间。
    pub fn run_display_schedule(
        &mut self,
        display_hz: u32,
        seconds: u32,
    ) -> Result<(), RuntimeError> {
        let frames = display_hz * seconds;
        let mut previous_target = 0u64;
        for i in 1..=frames {
            let target = (u64::from(i) * 1_000_000_000u64) / u64::from(display_hz);
            let dt = target.saturating_sub(previous_target);
            previous_target = target;
            self.run_frame(dt)?;
        }
        Ok(())
    }

    /// 从当前已提交权威状态一次性生成呈现快照；不读取墙钟或 GPU 状态。
    pub fn presentation_snapshot(&self, scene: &cs_scene::Scene) -> Option<PresentationSnapshot> {
        let state = self.state()?;
        let committed_step = self.runtime.counters().steps_committed;
        let object_states = scene
            .objects
            .iter()
            .map(|object| ObjectPresentationState {
                id: object.id,
                render_object_id: object.render_id,
                visible: object.visible,
                transform: object.transform,
            })
            .collect();
        let material_revisions = scene
            .objects
            .iter()
            .map(|object| MaterialPresentationRevision {
                object_id: object.id,
                render_object_id: object.render_id,
                material: object.material,
                opacity: object.opacity,
                revision: object.revision,
                texture_asset: object.texture_asset.map(|asset| asset.0),
            })
            .collect();
        Some(PresentationSnapshot {
            content_identity: self.descriptor.content_identity.clone(),
            scene_identity: self.descriptor.scene_identity.clone(),
            committed_step,
            light_step: light_step_for_logical_step(committed_step),
            camera: CameraSnapshot {
                eye: Vec3::from_array(state.eye),
                yaw_rad: state.yaw_rad,
                pitch_rad: state.pitch_rad,
            },
            viewport: Viewport {
                width: self.descriptor.viewport_width,
                height: self.descriptor.viewport_height,
            },
            object_states,
            material_revisions,
            scene_revision: scene.content_revision(),
        })
    }

    /// 将相机快照写成稳定的一行报告。
    pub fn snapshot_json(&self) -> String {
        let Some(s) = self.state() else {
            return "null".to_string();
        };
        let mut out = String::new();
        let _ = write!(
            out,
            "{{\"eye\":[{:.6},{:.6},{:.6}],\"yaw\":{:.6},\"pitch\":{:.6},\"grab\":{},\"paused\":{},\"exit\":{},\"steps\":{},\"light_step\":{},\"light_time_seconds\":{:.6}}}",
            s.eye[0],
            s.eye[1],
            s.eye[2],
            s.yaw_rad,
            s.pitch_rad,
            s.grab,
            s.paused,
            s.exit_requested,
            s.processed_steps,
            s.light_step(),
            s.light_time_seconds()
        );
        out
    }
}

/// 构造供桌面宿主或 Sparkle Harness 使用的权威 Runtime。
pub fn build_runtime(spawn_eye: Vec3) -> Result<Runtime, RuntimeError> {
    build_runtime_with_yaw(spawn_eye, 0.0)
}

pub fn build_runtime_with_yaw(
    spawn_eye: Vec3,
    spawn_yaw_rad: f32,
) -> Result<Runtime, RuntimeError> {
    let runtime = CsRuntime::new_with_yaw(spawn_eye, spawn_yaw_rad)?;
    Ok(runtime.runtime)
}

pub fn build_runtime_from_descriptor(descriptor: SessionDescriptor) -> Result<Runtime, RuntimeError> {
    let runtime = CsRuntime::from_descriptor(descriptor)?;
    Ok(runtime.runtime)
}

fn advance_authority(world: &mut World) {
    let input = world
        .resources
        .get::<InputSnapshot>()
        .cloned()
        .unwrap_or_default();
    let step = world
        .resources
        .get::<StepContext>()
        .map(|ctx| ctx.step)
        .unwrap_or(0);
    let exit = {
        let Some(state) = world.resources.get_mut::<CsState>() else {
            return;
        };
        state.advance(&input, step);
        state.exit_requested
    };
    if exit {
        if let Some(mailbox) = world.resources.get_mut::<sparkle_runtime::StepMailbox>() {
            mailbox.commands.push(RuntimeCommand::Exit { code: 0 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule_common(runtime: &mut CsRuntime) {
        runtime.queue_key(1, KEY_TAB, true).unwrap();
        runtime.queue_key(1, KEY_TAB, false).unwrap();
        runtime.queue_key(1, KEY_W, true).unwrap();
        runtime.queue_key(61, KEY_W, false).unwrap();
        runtime.queue_key(61, KEY_D, true).unwrap();
        runtime.queue_key(91, KEY_D, false).unwrap();
        runtime.queue_pointer(1, 640.0, 360.0).unwrap();
        runtime.queue_pointer(30, 680.0, 350.0).unwrap();
    }

    #[test]
    fn one_hundred_twenty_steps_are_deterministic_across_three_runs() {
        let mut digests = Vec::new();
        for _ in 0..3 {
            let mut rt = CsRuntime::new(Vec3::new(1.0, 2.0, 3.0)).unwrap();
            schedule_common(&mut rt);
            rt.run_fixed_steps(120).unwrap();
            assert_eq!(rt.steps_committed(), 120);
            digests.push(rt.digest());
        }
        assert_eq!(digests[0], digests[1]);
        assert_eq!(digests[1], digests[2]);
        assert!(digests[0].contains("steps=120"));
    }

    #[test]
    fn six_hundred_steps_match_across_display_refresh_rates() {
        let mut digests = Vec::new();
        for hz in [30, 60, 144] {
            let mut rt = CsRuntime::new(Vec3::new(1.0, 2.0, 3.0)).unwrap();
            schedule_common(&mut rt);
            rt.run_display_schedule(hz, 10).unwrap();
            assert_eq!(rt.steps_committed(), 600, "display hz={hz}");
            digests.push(rt.digest());
        }
        assert_eq!(digests[0], digests[1]);
        assert_eq!(digests[1], digests[2]);
    }

    #[test]
    fn zero_step_frame_does_not_advance_authority() {
        let mut rt = CsRuntime::new(Vec3::new(0.0, 0.0, 0.0)).unwrap();
        rt.queue_key(1, KEY_W, true).unwrap();
        rt.queue_key(1, KEY_TAB, true).unwrap();
        rt.run_fixed_steps(1).unwrap();
        let before = rt.digest();
        let report = rt.run_frame(0).unwrap();
        assert_eq!(report.planned_steps, 0);
        assert_eq!(rt.digest(), before);
        assert_eq!(rt.runtime().counters().zero_step_frames, 1);
    }

    #[test]
    fn repeated_capture_at_same_logical_step_does_not_change_state() {
        let mut rt = CsRuntime::new(Vec3::new(0.0, 1.0, 2.0)).unwrap();
        schedule_common(&mut rt);
        rt.run_fixed_steps(10).unwrap();
        let a = rt.snapshot_json();
        let b = rt.snapshot_json();
        assert_eq!(a, b);
    }

    #[test]
    fn input_edge_is_delivered_once() {
        let mut rt = CsRuntime::new(Vec3::ZERO).unwrap();
        rt.queue_key(1, KEY_TAB, true).unwrap();
        rt.queue_key(1, KEY_TAB, false).unwrap();
        rt.run_fixed_steps(3).unwrap();
        let state = rt.state().unwrap();
        assert!(state.grab);
        assert_eq!(state.input_capture_events, 1);
        assert_eq!(rt.runtime().counters().inputs_delivered, 2);
    }

    #[test]
    fn exit_is_committed_and_reopen_starts_with_fresh_state() {
        let mut rt = CsRuntime::new(Vec3::new(4.0, 5.0, 6.0)).unwrap();
        rt.queue_key(1, KEY_ESCAPE, true).unwrap();
        rt.run_fixed_steps(1).unwrap();
        assert!(rt.is_exited());
        assert_eq!(rt.exit_code(), Some(0));
        assert!(rt.run_fixed_steps(1).is_err());

        let fresh = CsRuntime::new(Vec3::new(4.0, 5.0, 6.0)).unwrap();
        assert!(!fresh.is_exited());
        assert_eq!(fresh.state().unwrap().processed_steps, 0);
    }
}
