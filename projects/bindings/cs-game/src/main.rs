//! CounterStrike 产品入口。
//!
//! 本阶段为无图形最小闭环：安装识别、只读资产加载、场景覆盖报告和 Sparkle 固定步运行时。
//! 图形呈现与截图经后续 Sparkle 三维 Harness 接口接入，不用旧窗口循环冒充。

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    process::ExitCode,
};

use cs_assets::{InstallLayout, LoadOptions, discover_install, load_map, resolve_install};
use cs_runtime::{CsRuntime, KEY_D, KEY_TAB, KEY_W, SessionDescriptor};
use cs_scene::Scene;
use cs_types::AssetError;

#[cfg(feature = "dx12")]
mod launch;
#[cfg(feature = "dx12")]
mod present;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Doctor,
    Inspect,
    Validate,
    Report,
    Capture,
    Launch,
    Help,
}

struct Options {
    command: Command,
    path: Option<PathBuf>,
    map: String,
    lenient: bool,
    steps: u32,
    frames: Option<u32>,
    out: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            command: Command::Help,
            path: None,
            map: "cs_italy".to_string(),
            lenient: false,
            steps: 600,
            frames: None,
            out: None,
        }
    }
}

fn main() -> ExitCode {
    let options = match parse_args() {
        Ok(v) => v,
        Err(message) => {
            eprintln!("counterstrike: {message}");
            return ExitCode::from(2);
        }
    };
    match run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("counterstrike: {message}");
            ExitCode::from(2)
        }
        Err(Failure::Asset(message)) => {
            eprintln!("counterstrike: {message}");
            ExitCode::from(1)
        }
    }
}

#[allow(dead_code)]
enum Failure {
    Usage(String),
    Asset(String),
}

impl From<AssetError> for Failure {
    fn from(value: AssetError) -> Self {
        Self::Asset(value.to_string())
    }
}

fn run(options: Options) -> Result<(), Failure> {
    match options.command {
        Command::Help => {
            print_help();
            Ok(())
        }
        Command::Doctor => command_doctor(&options),
        Command::Inspect => command_inspect(&options),
        Command::Validate => command_validate(&options),
        Command::Report => command_report(&options),
        Command::Capture => command_capture(&options),
        Command::Launch => command_launch(&options),
    }
}

fn command_doctor(options: &Options) -> Result<(), Failure> {
    let layout = discover_install(options.path.as_deref()).map_err(Failure::from)?;
    let scene = load_scene(&layout, options, false)?;
    let report = &scene.asset_report;
    let json = format!(
        "{{\"command\":\"doctor\",\"ok\":{},\"install\":{{\"root\":\"{}\",\"cstrike\":\"{}\",\"palette\":\"{}\"}},\"map\":\"{}\",\"source_faces\":{},\"accepted_faces\":{},\"excluded_faces\":{},\"missing_resources\":{},\"unsupported_features\":{},\"invalid_references\":{},\"renderable_meshes\":{},\"unclassified_faces\":{},\"issues\":{}}}",
        report.is_complete() && report.renderable_meshes > 0,
        json_escape(&layout.root.display().to_string()),
        json_escape(&layout.cstrike.display().to_string()),
        json_escape(&layout.palette.display().to_string()),
        json_escape(&scene.name),
        report.source_faces,
        report.accepted_faces,
        report.excluded_faces,
        report.missing_resources,
        report.unsupported_features,
        report.invalid_references,
        report.renderable_meshes,
        report.unclassified_faces(),
        report.issues.len()
    );
    println!("{json}");
    Ok(())
}

fn command_inspect(options: &Options) -> Result<(), Failure> {
    let layout = discover_install(options.path.as_deref()).map_err(Failure::from)?;
    let strict = !options.lenient && options.command == Command::Validate;
    let scene = load_scene(&layout, options, strict)?;
    let json = format!(
        "{{\"command\":\"inspect\",\"install\":\"{}\",\"map_name\":\"{}\",\"digest\":\"{}\",\"scene\":{}}}",
        json_escape(&layout.root.display().to_string()),
        json_escape(&scene.name),
        json_escape(&scene.digest()),
        scene.report_json()
    );
    println!("{json}");
    Ok(())
}

fn command_validate(options: &Options) -> Result<(), Failure> {
    let layout = discover_install(options.path.as_deref()).map_err(Failure::from)?;
    let scene = load_scene(&layout, options, true)?;
    scene.validate_strict()?;
    println!(
        "{{\"command\":\"validate\",\"exit_code\":0,\"passed\":true,\"map\":\"{}\",\"objects\":{},\"textures\":{},\"source_faces\":{},\"accepted_faces\":{},\"renderable_meshes\":{},\"unclassified_faces\":{}}}",
        json_escape(&scene.name),
        scene.objects.len(),
        scene.textures.len(),
        scene.asset_report.source_faces,
        scene.asset_report.accepted_faces,
        scene.asset_report.renderable_meshes,
        scene.asset_report.unclassified_faces()
    );
    Ok(())
}

fn command_report(options: &Options) -> Result<(), Failure> {
    let layout = discover_install(options.path.as_deref()).map_err(Failure::from)?;
    let scene = load_scene(&layout, options, true)?;
    scene.validate_strict()?;

    let steps = options.steps.max(1);
    let descriptor = session_descriptor(&scene, 1280, 720);
    let mut fixed_digests = Vec::new();
    for _ in 0..3 {
        let mut rt = CsRuntime::from_descriptor(descriptor.clone())
            .map_err(|e| Failure::Asset(e.to_string()))?;
        schedule_fixture(&mut rt)?;
        rt.run_fixed_steps(steps)
            .map_err(|e| Failure::Asset(e.to_string()))?;
        fixed_digests.push(rt.digest());
    }
    let fixed_consistent = fixed_digests.iter().all(|d| d == &fixed_digests[0]);

    let mut display_digests = Vec::new();
    for hz in [30, 60, 144] {
        let mut rt = CsRuntime::from_descriptor(descriptor.clone())
            .map_err(|e| Failure::Asset(e.to_string()))?;
        schedule_fixture(&mut rt)?;
        rt.run_display_schedule(hz, 10)
            .map_err(|e| Failure::Asset(e.to_string()))?;
        if rt.steps_committed() != 600 {
            return Err(Failure::Asset(format!(
                "display refresh {hz} Hz 未恰好提交 600 逻辑步，实际 {}",
                rt.steps_committed()
            )));
        }
        display_digests.push(rt.digest());
    }
    let display_consistent = display_digests.iter().all(|d| d == &display_digests[0]);

    let passed = scene.asset_report.is_strictly_valid() && fixed_consistent && display_consistent;
    let json = format!(
        "{{\"command\":\"report\",\"exit_code\":0,\"passed\":{},\"map\":{},\"session\":{},\"runtime\":{{\"fixed_steps\":{},\"fixed_consistent\":{},\"fixed_digest\":\"{}\",\"display_600_consistent\":{},\"display_digests\":[\"{}\",\"{}\",\"{}\"]}}}}",
        passed,
        scene.report_json(),
        descriptor_json(&descriptor),
        steps,
        fixed_consistent,
        json_escape(&fixed_digests[0]),
        display_consistent,
        json_escape(&display_digests[0]),
        json_escape(&display_digests[1]),
        json_escape(&display_digests[2])
    );
    if let Some(path) = &options.out {
        std::fs::write(path, &json)
            .map_err(|e| Failure::Asset(AssetError::io(path, &e).to_string()))?;
    }
    println!("{json}");
    if !passed {
        return Err(Failure::Asset("report 未通过全部一致性检查".to_string()));
    }
    Ok(())
}

fn command_capture(options: &Options) -> Result<(), Failure> {
    #[cfg(feature = "dx12")]
    {
        let layout = discover_install(options.path.as_deref()).map_err(Failure::from)?;
        let scene = load_scene(&layout, options, true)?;
        if !options.lenient {
            scene.validate_strict()?;
        }
        let descriptor = session_descriptor(
            &scene,
            present::DEFAULT_CAPTURE_WIDTH,
            present::DEFAULT_CAPTURE_HEIGHT,
        );
        let mut runtime = CsRuntime::from_descriptor(descriptor.clone())
            .map_err(|e| Failure::Asset(e.to_string()))?;
        schedule_fixture(&mut runtime)?;
        runtime
            .run_fixed_steps(options.steps)
            .map_err(|e| Failure::Asset(e.to_string()))?;
        let state = runtime
            .state()
            .ok_or_else(|| Failure::Asset("capture runtime missing state".to_string()))?
            .clone();
        let scene3d = present::scene_to_scene3d_view(
            &scene,
            state.eye(),
            state.yaw_rad,
            state.pitch_rad,
            present::DEFAULT_CAPTURE_WIDTH,
            present::DEFAULT_CAPTURE_HEIGHT,
        )
        .map_err(Failure::Asset)?;
        let camera_step = runtime.steps_committed();
        let captured = present::render_scene(&scene3d).map_err(Failure::Asset)?;
        let frame_step = runtime.steps_committed();
        let out = options
            .out
            .clone()
            .unwrap_or_else(|| PathBuf::from("counterstrike-capture.png"));
        let capture_json = present::write_capture(&out, &captured).map_err(Failure::Asset)?;
        let manifest_path = out.with_extension("capture.json");
        let manifest = format!(
            "{{\"command\":\"capture\",\"exit_code\":0,\"passed\":true,\"map\":\"{}\",\"session\":{},\"step\":{},\"camera_step\":{},\"frame_step\":{},\"light_step\":{},\"digest\":\"{}\",\"scene\":{},\"capture\":{}}}",
            json_escape(&scene.name),
            descriptor_json(&descriptor),
            runtime.steps_committed(),
            camera_step,
            frame_step,
            state.light_step(),
            json_escape(&runtime.digest()),
            scene.report_json(),
            capture_json
        );
        std::fs::write(&manifest_path, &manifest)
            .map_err(|e| Failure::Asset(AssetError::io(&manifest_path, &e).to_string()))?;
        println!("{manifest}");
        Ok(())
    }
    #[cfg(not(feature = "dx12"))]
    {
        let _ = options;
        Err(Failure::Usage(
            "capture 需要以 dx12 特性构建（cargo build --features dx12）".to_string(),
        ))
    }
}

fn command_launch(options: &Options) -> Result<(), Failure> {
    #[cfg(feature = "dx12")]
    {
        let layout = discover_install(options.path.as_deref()).map_err(Failure::from)?;
        let scene = load_scene(&layout, options, true)?;
        scene.validate_strict()?;
        let summary = launch::run(&scene, options.frames).map_err(Failure::Asset)?;
        if let Some(path) = &options.out {
            std::fs::write(path, &summary)
                .map_err(|e| Failure::Asset(AssetError::io(path, &e).to_string()))?;
        }
        println!("{summary}");
        Ok(())
    }
    #[cfg(not(feature = "dx12"))]
    {
        let _ = options;
        Err(Failure::Usage(
            "launch 需要以 dx12 特性构建（cargo build --features dx12）".to_string(),
        ))
    }
}

fn session_descriptor(scene: &Scene, width: u32, height: u32) -> SessionDescriptor {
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

fn descriptor_json(descriptor: &SessionDescriptor) -> String {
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

fn schedule_fixture(runtime: &mut CsRuntime) -> Result<(), Failure> {
    runtime
        .queue_key(1, KEY_TAB, true)
        .map_err(|e| Failure::Asset(e.to_string()))?;
    runtime
        .queue_key(1, KEY_TAB, false)
        .map_err(|e| Failure::Asset(e.to_string()))?;
    runtime
        .queue_key(1, KEY_W, true)
        .map_err(|e| Failure::Asset(e.to_string()))?;
    runtime
        .queue_key(61, KEY_W, false)
        .map_err(|e| Failure::Asset(e.to_string()))?;
    runtime
        .queue_key(61, KEY_D, true)
        .map_err(|e| Failure::Asset(e.to_string()))?;
    runtime
        .queue_key(91, KEY_D, false)
        .map_err(|e| Failure::Asset(e.to_string()))?;
    runtime
        .queue_pointer(1, 640.0, 360.0)
        .map_err(|e| Failure::Asset(e.to_string()))?;
    runtime
        .queue_pointer(30, 680.0, 350.0)
        .map_err(|e| Failure::Asset(e.to_string()))?;
    Ok(())
}

fn load_scene(layout: &InstallLayout, options: &Options, strict: bool) -> Result<Scene, Failure> {
    let map = load_map(
        layout,
        &options.map,
        LoadOptions {
            strict: strict && !options.lenient,
        },
    )?;
    Ok(Scene::from_map(map))
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        options.command = Command::Help;
        return Ok(options);
    }
    let mut index = 0usize;
    let first = &args[0];
    if !first.starts_with('-') {
        options.command = parse_command(first)?;
        index = 1;
    } else {
        options.command = Command::Launch;
    }
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "doctor" | "inspect" | "validate" | "report" | "capture" | "launch" | "help"
                if options.command == Command::Launch =>
            {
                options.command = parse_command(arg)?;
            }
            "--help" | "-h" => options.command = Command::Help,
            "--lenient" => options.lenient = true,
            "--path" | "-p" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "`--path` 后缺少路径".to_string())?;
                if value.trim().is_empty() {
                    return Err("`--path` 不能为空".to_string());
                }
                options.path = Some(PathBuf::from(value));
            }
            "--map" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "`--map` 后缺少地图名".to_string())?;
                if value.trim().is_empty() {
                    return Err("`--map` 不能为空".to_string());
                }
                options.map = value.clone();
            }
            "--steps" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "`--steps` 后缺少步数".to_string())?;
                options.steps = value
                    .parse::<u32>()
                    .map_err(|_| format!("无效步数：{value}"))?;
            }
            "--frames" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "`--frames` 后缺少帧数".to_string())?;
                options.frames = Some(
                    value
                        .parse::<u32>()
                        .map_err(|_| format!("无效帧数：{value}"))?,
                );
            }
            "--out" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "`--out` 后缺少路径".to_string())?;
                options.out = Some(PathBuf::from(value));
            }
            other => {
                if let Some(value) = other.strip_prefix("--path=") {
                    options.path = Some(PathBuf::from(value));
                } else if let Some(value) = other.strip_prefix("--map=") {
                    options.map = value.to_string();
                } else if let Some(value) = other.strip_prefix("--steps=") {
                    options.steps = value
                        .parse::<u32>()
                        .map_err(|_| format!("无效步数：{value}"))?;
                } else if let Some(value) = other.strip_prefix("--frames=") {
                    options.frames = Some(
                        value
                            .parse::<u32>()
                            .map_err(|_| format!("无效帧数：{value}"))?,
                    );
                } else if let Some(value) = other.strip_prefix("--out=") {
                    options.out = Some(PathBuf::from(value));
                } else {
                    return Err(format!("未知参数：{other}"));
                }
            }
        }
        index += 1;
    }
    Ok(options)
}

fn parse_command(value: &str) -> Result<Command, String> {
    match value {
        "doctor" => Ok(Command::Doctor),
        "inspect" => Ok(Command::Inspect),
        "validate" => Ok(Command::Validate),
        "report" => Ok(Command::Report),
        "capture" => Ok(Command::Capture),
        "launch" => Ok(Command::Launch),
        "help" => Ok(Command::Help),
        other => Err(format!("未知命令：{other}")),
    }
}

fn print_help() {
    println!(
        "counterstrike — GoldSrc / Counter-Strike 兼容运行时\n\n\
         用法:\n  \
         counterstrike doctor   [--path <Half-Life>] [--map <name>]\n  \
         counterstrike inspect  [--path <Half-Life>] [--map <name>] [--lenient]\n  \
         counterstrike validate [--path <Half-Life>] [--map <name>]\n  \
         counterstrike report   [--path <Half-Life>] [--map <name>] [--steps <n>] [--out <file>]\n  \
         counterstrike capture  [--path <Half-Life>] [--map <name>] [--out <file>] [--lenient]\n  \
         counterstrike launch   [--path <Half-Life>] [--map <name>] [--frames <n>] [--out <file>]\n\n\
         半条命安装根必须包含 hl.exe、cstrike/ 与 valve/gfx/palette.lmp。"
    );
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
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

#[allow(dead_code)]
fn _resolve_path(path: &Path) -> Result<InstallLayout, AssetError> {
    resolve_install(path)
}
