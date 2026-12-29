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

/// 相机与生命周期权威状态。
#[derive(Debug, Clone, PartialEq)]
pub struct CsState {
    pub spawn_eye: [f32; 3],
    pub eye: [f32; 3],
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub grab: bool,
    pub exit_requested: bool,
    pub input_capture_events: u64,
    pub processed_steps: u64,
    last_pointer: Option<(f32, f32)>,
}

impl CsState {
    pub fn new(spawn_eye: Vec3) -> Self {
        Self {
            spawn_eye: spawn_eye.to_array(),
            eye: spawn_eye.to_array(),
            yaw_rad: 0.0,
            pitch_rad: 0.0,
            grab: false,
            exit_requested: false,
            input_capture_events: 0,
            processed_steps: 0,
            last_pointer: None,
        }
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

    pub fn digest(&self) -> String {
        format!(
            "eye=[{:.4},{:.4},{:.4}] yaw={:.5} pitch={:.5} grab={} exit={} captures={} steps={}",
            self.eye[0],
            self.eye[1],
            self.eye[2],
            self.yaw_rad,
            self.pitch_rad,
            self.grab,
            self.exit_requested,
            self.input_capture_events,
            self.processed_steps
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
                self.last_pointer = Some((input.pointer_x, input.pointer_y));
            }
            self.input_capture_events += 1;
        }
        if input.pressed.contains(&KEY_R) {
            self.eye = self.spawn_eye;
            self.yaw_rad = 0.0;
            self.pitch_rad = 0.0;
        }
        let pointer_delta = match self.last_pointer {
            Some((px, py)) if self.grab => {
                let d = (input.pointer_x - px, input.pointer_y - py);
                self.last_pointer = Some((input.pointer_x, input.pointer_y));
                d
            }
            _ => {
                self.last_pointer = Some((input.pointer_x, input.pointer_y));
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
}

impl CsRuntime {
    pub fn new(spawn_eye: Vec3) -> Result<Self, RuntimeError> {
        Self::new_with_yaw(spawn_eye, 0.0)
    }

    /// 以地图出生朝向创建运行时；初始朝向仍由 `CsState.yaw_rad` 唯一保存。
    pub fn new_with_yaw(spawn_eye: Vec3, spawn_yaw_rad: f32) -> Result<Self, RuntimeError> {
        Ok(Self {
            runtime: build_runtime_with_yaw(spawn_eye, spawn_yaw_rad)?,
        })
    }

    pub fn from_runtime(runtime: Runtime) -> Self {
        Self { runtime }
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut Runtime {
        &mut self.runtime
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

    /// 将相机快照写成稳定的一行报告。
    pub fn snapshot_json(&self) -> String {
        let Some(s) = self.state() else {
            return "null".to_string();
        };
        let mut out = String::new();
        let _ = write!(
            out,
            "{{\"eye\":[{:.6},{:.6},{:.6}],\"yaw\":{:.6},\"pitch\":{:.6},\"grab\":{},\"exit\":{},\"steps\":{}}}",
            s.eye[0],
            s.eye[1],
            s.eye[2],
            s.yaw_rad,
            s.pitch_rad,
            s.grab,
            s.exit_requested,
            s.processed_steps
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
    let mut runtime = Runtime::with_clock(60, 8).map_err(RuntimeError::Clock)?;
    let mut state = CsState::new(spawn_eye);
    state.yaw_rad = spawn_yaw_rad;
    runtime.world_mut().resources.insert(state);
    runtime.add_system_fn("cs.authority", |world: &mut World| advance_authority(world));
    Ok(runtime)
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
