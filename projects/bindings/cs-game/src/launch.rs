//! 正式桌面启动：Win32 窗口 + Sparkle Runtime 固定步 + Sparkle DX12 原生交换链呈现。
//!
//! 本模块不实现第二套相机或时钟：输入事件投递到 `CsRuntime`，相机状态只读自
//! `CsState`，每帧画面由 `Dx12Scene3dRenderer` 在本机 GPU 上重绘并通过 DXGI
//! flip-model 交换链呈现到窗口；窗口不经过 GDI 像素搬运。

#![cfg(windows)]

use std::cell::{Cell, RefCell};
use std::time::Instant;

use cs_runtime::{
    CsRuntime, KEY_A, KEY_D, KEY_DOWN, KEY_ESCAPE, KEY_LCTRL, KEY_LEFT, KEY_LSHIFT, KEY_R,
    KEY_RIGHT, KEY_S, KEY_SPACE, KEY_TAB, KEY_UP, KEY_W,
};
use cs_scene::Scene;
use sparkle_harness::{Dx12Scene3dRenderer, Scene3dRenderer};

use crate::present;

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;

type Handle = isize;
type Hwnd = Handle;
type Hinstance = Handle;
type Hbrush = Handle;
type Hicon = Handle;
type Hcursor = Handle;
type Wparam = usize;
type Lparam = isize;
type Lresult = isize;

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wparam: Wparam,
    lparam: Lparam,
    time: u32,
    pt: Point,
}

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
    cls_extra: i32,
    wnd_extra: i32,
    instance: Hinstance,
    icon: Hicon,
    cursor: Hcursor,
    background: Hbrush,
    menu_name: *const u16,
    class_name: *const u16,
    icon_small: Hicon,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: Handle,
        instance: Hinstance,
        param: *mut core::ffi::c_void,
    ) -> Hwnd;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: Wparam, lparam: Lparam) -> Lresult;
    fn ShowWindow(hwnd: Hwnd, command: i32) -> i32;
    fn UpdateWindow(hwnd: Hwnd) -> i32;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn PostQuitMessage(code: i32);
    fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> Lresult;
    fn LoadCursorW(instance: Hinstance, name: Handle) -> Hcursor;
    fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, ex_style: u32) -> i32;
    fn ValidateRect(hwnd: Hwnd, rect: *const Rect) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn Sleep(ms: u32);
}

#[derive(Clone, Copy)]
enum RawInput {
    Key(u16, bool),
    Mouse(i32, i32),
}

thread_local! {
    static QUEUE: RefCell<Vec<RawInput>> = const { RefCell::new(Vec::new()) };
    static PAINT_DIRTY: Cell<bool> = const { Cell::new(false) };
}

const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_PAINT: u32 = 0x000F;
const WM_CLOSE: u32 = 0x0010;
const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_QUIT: u32 = 0x0012;
const PM_REMOVE: u32 = 1;
const SW_SHOW: i32 = 5;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const COLOR_WINDOW: usize = 6;
const IDC_ARROW: usize = 32512;

unsafe extern "system" fn wnd_proc(
    hwnd: Hwnd,
    msg: u32,
    wparam: Wparam,
    lparam: Lparam,
) -> Lresult {
    match msg {
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_PAINT => {
            PAINT_DIRTY.with(|d| d.set(true));
            unsafe { ValidateRect(hwnd, std::ptr::null()) };
            0
        }
        WM_SIZE => {
            PAINT_DIRTY.with(|d| d.set(true));
            0
        }
        WM_KEYDOWN => {
            let repeat = (lparam & (1 << 30)) != 0;
            if !repeat {
                QUEUE.with(|q| q.borrow_mut().push(RawInput::Key(wparam as u16, true)));
            }
            0
        }
        WM_KEYUP => {
            QUEUE.with(|q| q.borrow_mut().push(RawInput::Key(wparam as u16, false)));
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xffff) as u16 as i16 as i32;
            let y = ((lparam >> 16) & 0xffff) as u16 as i16 as i32;
            QUEUE.with(|q| q.borrow_mut().push(RawInput::Mouse(x, y)));
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn map_key(vk: u16) -> Option<u32> {
    match vk as u8 {
        b'A' => Some(KEY_A),
        b'D' => Some(KEY_D),
        b'R' => Some(KEY_R),
        b'S' => Some(KEY_S),
        b'W' => Some(KEY_W),
        b' ' => Some(KEY_SPACE),
        0x10 => Some(KEY_LSHIFT),
        0x11 => Some(KEY_LCTRL),
        0x25 => Some(KEY_LEFT),
        0x26 => Some(KEY_UP),
        0x27 => Some(KEY_RIGHT),
        0x28 => Some(KEY_DOWN),
        0x1B => Some(KEY_ESCAPE),
        0x09 => Some(KEY_TAB),
        _ => None,
    }
}

struct Window {
    hwnd: Hwnd,
    instance: Hinstance,
}

impl Window {
    fn create(title: &str) -> Result<Self, String> {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = wide("CounterStrikeWindow");
            let class_ex = WndClassExW {
                cb_size: std::mem::size_of::<WndClassExW>() as u32,
                style: 0,
                wnd_proc: Some(wnd_proc),
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: 0,
                cursor: LoadCursorW(0, IDC_ARROW as Handle),
                background: (COLOR_WINDOW + 1) as Hbrush,
                menu_name: std::ptr::null(),
                class_name: class.as_ptr(),
                icon_small: 0,
            };
            let atom = RegisterClassExW(&class_ex);
            if atom == 0 {
                return Err("RegisterClassExW 失败".to_string());
            }
            let title_w = wide(title);
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            let mut outer = Rect {
                left: 0,
                top: 0,
                right: WIDTH as i32,
                bottom: HEIGHT as i32,
            };
            AdjustWindowRectEx(&mut outer, style, 0, 0);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title_w.as_ptr(),
                style,
                0x8000_0000u32 as i32,
                0x8000_0000u32 as i32,
                outer.right - outer.left,
                outer.bottom - outer.top,
                0,
                0,
                instance,
                std::ptr::null_mut(),
            );
            if hwnd == 0 {
                return Err("CreateWindowExW 失败".to_string());
            }
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
            Ok(Self { hwnd, instance })
        }
    }

    fn pump(&self, quit: &mut bool, inputs: &mut Vec<RawInput>) -> Result<(), String> {
        unsafe {
            let mut msg = Msg {
                hwnd: 0,
                message: 0,
                wparam: 0,
                lparam: 0,
                time: 0,
                pt: Point { x: 0, y: 0 },
            };
            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    *quit = true;
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        QUEUE.with(|q| inputs.append(&mut q.borrow_mut()));
        Ok(())
    }

    }

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.instance;
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

/// 启动真实窗口并推进产品运行时；`max_frames` 供自动化冒烟在若干呈现帧后正常关闭。
pub fn run(scene: &Scene, max_frames: Option<u32>) -> Result<String, String> {
    if scene.objects.is_empty() {
        return Err("scene has no renderable objects".to_string());
    }
    let window = Window::create(&format!("CounterStrike — {}", scene.name))?;
    let mut renderer = Dx12Scene3dRenderer::new().map_err(|e| e.to_string())?;
    renderer
        .attach_swapchain(window.hwnd, WIDTH, HEIGHT)
        .map_err(|e| e.to_string())?;
    let mut runtime =
        CsRuntime::new_with_yaw(scene.spawn_eye, scene.spawn_yaw_rad).map_err(|e| e.to_string())?;
    let mut camera = (scene.spawn_eye, scene.spawn_yaw_rad, 0.0f32);
    let mut scene3d =
        present::scene_to_scene3d_view(scene, camera.0, camera.1, camera.2, WIDTH, HEIGHT)?;
    // First present renders on the GPU and flips the swap chain; the window path
    // never requests a full colour/ID/depth CPU readback.
    let first = renderer.present_scene(&scene3d).map_err(|e| e.to_string())?;
    let backend = renderer.backend_name().to_string();
    let device = renderer.device_identity().to_string();
    let mut draw_calls = first.draw_calls;
    let mut triangles = first.triangles;
    let animated_lights = present::scene_has_animated_lightmaps(scene);
    let light_clock = Instant::now();
    let mut light_step = 0i64;

    let mut quit = false;
    let mut inputs = Vec::new();
    let mut ticks = 0u32;
    let mut presented = 1u32;
    let mut relit = 1u32;
    let mut dirty = false;
    let mut quit_reason = "closed";
    loop {
        window.pump(&mut quit, &mut inputs)?;
        if quit {
            break;
        }
        if PAINT_DIRTY.with(|d| d.replace(false)) {
            dirty = true;
        }
        let next_step = runtime.steps_committed() + 1;
        if !runtime.is_exited() {
            let grab = runtime.state().map(|s| s.grab).unwrap_or(false);
            for input in inputs.drain(..) {
                match input {
                    RawInput::Key(vk, pressed) => {
                        if let Some(code) = map_key(vk) {
                            runtime
                                .queue_key(next_step, code, pressed)
                                .map_err(|e| e.to_string())?;
                        }
                    }
                    RawInput::Mouse(x, y) if grab => {
                        runtime
                            .queue_pointer(next_step, x as f32, y as f32)
                            .map_err(|e| e.to_string())?;
                    }
                    RawInput::Mouse(_, _) => {}
                }
            }
            runtime.run_frame(16_666_667).map_err(|e| e.to_string())?;
            if runtime.is_exited() {
                quit_reason = "runtime-exit";
                break;
            }
            if let Some(state) = runtime.state() {
                let now = (state.eye(), state.yaw_rad, state.pitch_rad);
                let current_light_step = if animated_lights {
                    (light_clock.elapsed().as_secs_f32() / 0.1).floor() as i64
                } else {
                    light_step
                };
                if now != camera || current_light_step != light_step {
                    camera = now;
                    light_step = current_light_step;
                    scene3d = present::scene_to_scene3d_view_at(
                        scene,
                        camera.0,
                        camera.1,
                        camera.2,
                        WIDTH,
                        HEIGHT,
                        light_step as f32 * 0.1,
                    )?;
                    let frame = renderer.present_scene(&scene3d).map_err(|e| e.to_string())?;
                    draw_calls = frame.draw_calls;
                    triangles = frame.triangles;
                    relit += 1;
                    presented += 1;
                    dirty = false;
                }
            }
        }
        if dirty {
            renderer.present_scene(&scene3d).map_err(|e| e.to_string())?;
            presented += 1;
            dirty = false;
        }
        ticks += 1;
        if max_frames.is_some_and(|limit| ticks >= limit) {
            quit_reason = "frame-limit";
            break;
        }
        unsafe { Sleep(16) };
    }
    let steps = runtime.steps_committed();
    let snapshot = runtime.snapshot_json();
    Ok(format!(
        "{{\"command\":\"launch\",\"passed\":true,\"map\":\"{}\",\"window_created\":true,\"present_mode\":\"dxgi-swapchain\",\"width\":{},\"height\":{},\"max_frames\":{},\"ticks\":{},\"presented_frames\":{},\"rendered_frames\":{},\"full_readbacks\":{},\"quit_reason\":\"{}\",\"steps\":{},\"backend\":\"{}\",\"device\":\"{}\",\"draw_calls\":{},\"triangles\":{},\"snapshot\":{}}}",
        crate::json_escape(&scene.name),
        WIDTH,
        HEIGHT,
        max_frames
            .map(|n| n.to_string())
            .unwrap_or_else(|| "null".to_string()),
        ticks,
        presented,
        relit,
        renderer.readback_count(),
        quit_reason,
        steps,
        crate::json_escape(&backend),
        crate::json_escape(&device),
        draw_calls,
        triangles,
        snapshot
    ))
}
