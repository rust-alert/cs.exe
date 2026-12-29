//! Half-Life / Counter-Strike 安装发现和目录布局。

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use cs_types::AssetError;

/// 已校验的安装布局。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallLayout {
    /// 用户给定的 Half-Life 安装根（包含 `hl.exe`）。
    pub root: PathBuf,
    /// `valve/` 共享内容。
    pub valve: PathBuf,
    /// `cstrike/` Counter-Strike 模组。
    pub cstrike: PathBuf,
    /// `valve/gfx/palette.lmp`。
    pub palette: PathBuf,
}

/// 校验并规范化安装根。
pub fn resolve_install(root: &Path) -> Result<InstallLayout, AssetError> {
    let root = root.canonicalize().map_err(|e| AssetError::io(root, &e))?;
    let hl_exe = root.join("hl.exe");
    if !hl_exe.is_file() {
        return Err(AssetError::install(format!(
            "不是 Half-Life 安装根（缺少 hl.exe）：{}",
            root.display()
        )));
    }
    let valve = root.join("valve");
    let cstrike = root.join("cstrike");
    if !cstrike.is_dir() {
        return Err(AssetError::install(format!(
            "缺少 cstrike 模组目录：{}",
            cstrike.display()
        )));
    }
    let palette = valve.join("gfx").join("palette.lmp");
    if !palette.is_file() {
        return Err(AssetError::install(format!(
            "缺少调色板 palette.lmp：{}",
            palette.display()
        )));
    }
    Ok(InstallLayout {
        root,
        valve,
        cstrike,
        palette,
    })
}

impl InstallLayout {
    /// 返回该安装中可读取的地图路径。
    pub fn map_path(&self, name: &str) -> PathBuf {
        let stem = name.trim_end_matches(".bsp");
        self.cstrike.join("maps").join(format!("{stem}.bsp"))
    }
}

/// 在 `cstrike/maps` 查找 `.bsp`。
pub fn discover_map(layout: &InstallLayout, name: &str) -> Result<PathBuf, AssetError> {
    let path = layout.map_path(name);
    if path.is_file() {
        return Ok(path);
    }
    Err(AssetError::install(format!(
        "找不到地图：{}",
        path.display()
    )))
}

/// 自动发现本机 Steam / Half-Life 安装；显式路径优先。
pub fn discover_install(explicit: Option<&Path>) -> Result<InstallLayout, AssetError> {
    if let Some(path) = explicit {
        return resolve_install(path);
    }
    if let Ok(value) = std::env::var("CS_CONTENT") {
        let path = PathBuf::from(value);
        if !path.as_os_str().is_empty() {
            return resolve_install(&path);
        }
    }
    for candidate in candidate_install_roots() {
        if let Ok(layout) = resolve_install(&candidate) {
            return Ok(layout);
        }
    }
    Err(AssetError::install(
        "没有找到本机 Half-Life（hl.exe + cstrike）。请用 --path 指定安装根，或设置 CS_CONTENT",
    ))
}

fn candidate_install_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut steam_roots = Vec::new();
    if cfg!(windows) {
        if let Some(registry_path) = registry_steam_path() {
            steam_roots.push(registry_path);
        }
        if let Ok(base) = std::env::var("ProgramFiles(x86)") {
            steam_roots.push(PathBuf::from(base).join("Steam"));
        }
        if let Ok(base) = std::env::var("ProgramFiles") {
            steam_roots.push(PathBuf::from(base).join("Steam"));
        }
        for drive in ["C:", "D:", "E:", "F:"] {
            steam_roots.push(PathBuf::from(format!("{drive}\\SteamLibrary")));
        }
    }
    for steam in steam_roots {
        let mut libraries = vec![steam.clone()];
        let vdf = steam.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = std::fs::read_to_string(&vdf) {
            libraries.extend(parse_library_paths(&text));
        }
        for library in libraries {
            roots.push(library.join("steamapps").join("common").join("Half-Life"));
        }
    }
    if cfg!(windows) {
        roots.push(PathBuf::from(r"D:\SteamLibrary\steamapps\common\Half-Life"));
    }
    roots
}

fn registry_steam_path() -> Option<PathBuf> {
    let output = Command::new("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = decode_reg_output(&output.stdout);
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(pos) = trimmed.find("REG_") {
            let rest = &trimmed[pos..];
            let mut parts = rest.splitn(2, char::is_whitespace);
            let _kind = parts.next()?;
            let value = parts.next()?.trim();
            if !value.is_empty() {
                return Some(PathBuf::from(value));
            }
        }
    }
    None
}

fn decode_reg_output(bytes: &[u8]) -> String {
    if bytes.iter().filter(|&&b| b == 0).count() > bytes.len() / 4 {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn parse_library_paths(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(key) = rest.find("\"path\"") {
        let after = &rest[key + 6..];
        let Some(first) = after.find('"') else { break };
        let after = &after[first + 1..];
        let Some(second) = after.find('"') else { break };
        let value = &after[..second];
        if !value.is_empty() {
            out.push(PathBuf::from(value.replace("\\\\", "\\")));
        }
        rest = &after[second + 1..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_library_folders_vdf() {
        let vdf = r#"
            "libraryfolders"
            {
                "0" { "path" "C:\\Program Files (x86)\\Steam" }
                "1" { "path" "D:\\SteamLibrary" }
            }
        "#;
        let paths = parse_library_paths(vdf);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[1], PathBuf::from(r"D:\SteamLibrary"));
    }
}
