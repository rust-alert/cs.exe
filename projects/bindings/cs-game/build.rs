//! 把产品提交与 Boost 固定修订写入编译期身份，供 capture/launch/report 报告绑定。

use std::path::PathBuf;
use std::process::Command;

fn find_workspace_root(manifest_dir: &str) -> PathBuf {
    // projects/bindings/cs-game -> workspace root
    PathBuf::from(manifest_dir)
        .join("..")
        .join("..")
        .join("..")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(manifest_dir))
}

fn git_head(root: &PathBuf) -> String {
    if let Ok(sha) = std::env::var("CS_BUILD_SHA") {
        if !sha.trim().is_empty() {
            return sha.trim().to_string();
        }
    }
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

fn boost_rev(root: &PathBuf) -> String {
    if let Ok(rev) = std::env::var("CS_BOOST_REV") {
        if !rev.trim().is_empty() {
            return rev.trim().to_string();
        }
    }
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("sparkle-renderer") {
            if let Some(pos) = trimmed.find("rev = \"") {
                let rest = &trimmed[pos + 7..];
                if let Some(end) = rest.find('"') {
                    return rest[..end].to_string();
                }
            }
        }
    }
    "unknown".to_string()
}

fn main() {
    println!("cargo:rerun-if-env-changed=CS_BUILD_SHA");
    println!("cargo:rerun-if-env-changed=CS_BOOST_REV");
    println!("cargo:rerun-if-changed=../../../Cargo.toml");
    println!("cargo:rerun-if-changed=../../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../../.git/refs/heads/dev");
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let root = find_workspace_root(&manifest_dir);
    println!("cargo:rustc-env=CS_BUILD_SHA={}", git_head(&root));
    println!("cargo:rustc-env=CS_BOOST_REV={}", boost_rev(&root));
}
