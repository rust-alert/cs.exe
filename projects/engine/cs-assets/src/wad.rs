//! WAD2 / WAD3 纹理包读取。
//!
//! 每个纹理保留来源 WAD、遮罩类别与完整 RGBA；读取失败写入诊断，不再静默丢弃。

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use cs_types::{AssetError, TextureKind};

use crate::{install::InstallLayout, palette};

/// 解码后的纹理。
#[derive(Debug, Clone)]
pub struct WadTexture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub kind: TextureKind,
    pub source_wad: PathBuf,
}

/// 多 WAD 合并查找表（小写名 → 纹理）。
#[derive(Debug, Default)]
pub struct WadBundle {
    textures: HashMap<String, WadTexture>,
    loaded_files: Vec<PathBuf>,
    failures: Vec<String>,
}

impl WadBundle {
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    pub fn texture_names(&self) -> Vec<&str> {
        self.textures.keys().map(|s| s.as_str()).collect()
    }

    pub fn get(&self, name: &str) -> Option<&WadTexture> {
        self.textures.get(&name.to_ascii_lowercase())
    }

    pub fn loaded_files(&self) -> &[PathBuf] {
        &self.loaded_files
    }

    pub fn failures(&self) -> &[String] {
        &self.failures
    }

    pub fn push_failure(&mut self, message: impl Into<String>) {
        self.failures.push(message.into());
    }

    /// 读取一个 WAD 文件。单个坏 lump 不使整包崩溃，但会作为失败记录。
    pub fn insert_wad(&mut self, path: &Path, palette: &[u8]) -> Result<usize, AssetError> {
        let bytes = std::fs::read(path).map_err(|e| AssetError::io(path, &e))?;
        if bytes.len() < 12 {
            return Err(AssetError::format(format!("WAD 过短：{}", path.display())));
        }
        let magic = &bytes[0..4];
        if magic != b"WAD2" && magic != b"WAD3" {
            return Err(AssetError::format(format!(
                "不是 WAD2/WAD3：{}",
                path.display()
            )));
        }
        let num_lumps = read_i32(&bytes, 4)?;
        let info_ofs = read_i32(&bytes, 8)?;
        if num_lumps < 0 || info_ofs < 0 {
            return Err(AssetError::format(format!(
                "WAD 目录字段非法：{}",
                path.display()
            )));
        }
        let num_lumps = num_lumps as usize;
        let info_ofs = info_ofs as usize;
        let mut loaded = 0usize;
        for i in 0..num_lumps {
            let Some(base) = info_ofs.checked_add(i.saturating_mul(32)) else {
                break;
            };
            if base + 32 > bytes.len() {
                self.failures
                    .push(format!("{}: lump 目录第 {i} 项越界", path.display()));
                break;
            }
            let ofs = read_i32(&bytes, base)?;
            let size = read_i32(&bytes, base + 8)?;
            let typ = bytes[base + 12];
            let name = c_str(&bytes[base + 16..base + 32]);
            if typ != 0x43 || size <= 0 || ofs < 0 {
                continue;
            }
            let (ofs, size) = (ofs as usize, size as usize);
            if ofs.checked_add(size).is_none_or(|end| end > bytes.len()) {
                self.failures
                    .push(format!("{}: 纹理 {name} 数据越界", path.display()));
                continue;
            }
            let lower = name.to_ascii_lowercase();
            let kind = if lower.starts_with('{') {
                TextureKind::Masked
            } else {
                TextureKind::Opaque
            };
            let wad3 = magic == b"WAD3";
            match decode_miptex(&lower, &bytes[ofs..ofs + size], palette, kind, path, wad3) {
                Some(texture) => {
                    self.textures.insert(lower, texture);
                    loaded += 1;
                }
                None => {
                    self.failures
                        .push(format!("{}: 无法解码纹理 {name}", path.display()));
                }
            }
        }
        if !self.loaded_files.iter().any(|p| p == path) {
            self.loaded_files.push(path.to_path_buf());
        }
        Ok(loaded)
    }
}

/// 打开常用 WAD 集合。缺失的可选 WAD 不视为错误，读取失败会记录在 `failures`。
pub fn open_bundle(layout: &InstallLayout) -> Result<WadBundle, AssetError> {
    let palette = palette::load(&layout.palette)?;
    let mut bundle = WadBundle::default();
    let candidates = [
        layout.valve.join("halflife.wad"),
        layout.cstrike.join("cstrike.wad"),
        layout.cstrike.join("itsitaly.wad"),
        layout.cstrike.join("cs_dust.wad"),
        layout.cstrike.join("de_aztec.wad"),
    ];
    for path in candidates {
        if path.is_file() {
            if let Err(err) = bundle.insert_wad(&path, &palette) {
                bundle.failures.push(err.to_string());
            }
        }
    }
    Ok(bundle)
}

/// 按 BSP entity 的 `wad` 字段加载额外 WAD。缺失或损坏的文件名写入 failures。
pub fn load_named_wads(
    bundle: &mut WadBundle,
    layout: &InstallLayout,
    names: &[String],
    palette: &[u8],
) -> Result<(), AssetError> {
    for name in names {
        let file = Path::new(name)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty());
        let Some(file) = file else { continue };
        if bundle.loaded_files.iter().any(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().eq_ignore_ascii_case(&file))
                .unwrap_or(false)
        }) {
            continue;
        }
        let mut found = false;
        for base in [
            layout.cstrike.as_path(),
            layout.valve.as_path(),
            layout.root.as_path(),
        ] {
            let path = base.join(&file);
            if path.is_file() {
                found = true;
                if let Err(err) = bundle.insert_wad(&path, palette) {
                    bundle.failures.push(err.to_string());
                }
                break;
            }
        }
        if !found {
            bundle
                .failures
                .push(format!("找不到 entity 引用的 WAD：{}", name));
        }
    }
    Ok(())
}

fn decode_miptex(
    name: &str,
    lump: &[u8],
    palette: &[u8],
    kind: TextureKind,
    source: &Path,
    wad3: bool,
) -> Option<WadTexture> {
    if lump.len() < 40 {
        return None;
    }
    let width = read_u32_at(lump, 16)?;
    let height = read_u32_at(lump, 20)?;
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return None;
    }
    let mip_offsets = [
        read_u32_at(lump, 24)? as usize,
        read_u32_at(lump, 28)? as usize,
        read_u32_at(lump, 32)? as usize,
        read_u32_at(lump, 36)? as usize,
    ];
    let mip0_ofs = mip_offsets[0];
    let px_count = (width as usize).checked_mul(height as usize)?;
    let end = mip0_ofs.checked_add(px_count)?;
    if end > lump.len() {
        return None;
    }
    let index = &lump[mip0_ofs..end];
    // WAD3 在四张 mip（宽/1、/2、/4、/8）之后附带本纹理自有调色板：
    // uint16 palette_size + RGB 三字节条目。GoldSrc 纹理颜色须用这张内嵌表，
    // 不能用 gfx/palette.lmp 直接映射，否则画面会成为彩色噪点。
    let mut embedded_rgba: Option<Vec<u8>> = None;
    if wad3 && mip_offsets[3] > mip_offsets[2] && mip_offsets[3] > mip_offsets[1] {
        let last_w = (width / 8).max(1) as usize;
        let last_h = (height / 8).max(1) as usize;
        let pal_ofs = mip_offsets[3].checked_add(last_w.checked_mul(last_h)?)?;
        if pal_ofs + 2 <= lump.len() {
            let count = u16::from_le_bytes([lump[pal_ofs], lump[pal_ofs + 1]]);
            let count = count.min(256) as usize;
            let rgb_start = pal_ofs + 2;
            if count > 0 && rgb_start + count * 3 <= lump.len() {
                let mut rgba = Vec::with_capacity(count * 4);
                for i in 0..count {
                    rgba.push(lump[rgb_start + i * 3]);
                    rgba.push(lump[rgb_start + i * 3 + 1]);
                    rgba.push(lump[rgb_start + i * 3 + 2]);
                    rgba.push(255);
                }
                embedded_rgba = Some(rgba);
            }
        }
    }
    let rgba = match kind {
        TextureKind::Opaque => palette::index_to_rgba(
            index,
            embedded_rgba.as_deref().unwrap_or(palette),
            width,
            height,
        ),
        TextureKind::Masked => palette::index_to_rgba_masked(
            index,
            embedded_rgba.as_deref().unwrap_or(palette),
            width,
            height,
        ),
    };
    Some(WadTexture {
        name: name.to_string(),
        width,
        height,
        rgba,
        kind,
        source_wad: source.to_path_buf(),
    })
}

fn read_i32(data: &[u8], ofs: usize) -> Result<i32, AssetError> {
    let end = ofs
        .checked_add(4)
        .ok_or_else(|| AssetError::format("WAD 偏移溢出"))?;
    let slice = data
        .get(ofs..end)
        .ok_or_else(|| AssetError::format("WAD 读取越界"))?;
    Ok(i32::from_le_bytes(slice.try_into().unwrap()))
}

fn read_u32_at(data: &[u8], ofs: usize) -> Option<u32> {
    let end = ofs.checked_add(4)?;
    Some(u32::from_le_bytes(data.get(ofs..end)?.try_into().ok()?))
}

fn c_str(raw: &[u8]) -> &str {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    std::str::from_utf8(&raw[..end]).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_miptex(embedded: bool) -> Vec<u8> {
        // 4x4：四张 mip 为 16、4、1、1 字节，内嵌调色板紧随其后。
        let mut lump = vec![0u8; 40];
        lump[..4].copy_from_slice(b"test");
        lump[16..20].copy_from_slice(&4u32.to_le_bytes());
        lump[20..24].copy_from_slice(&4u32.to_le_bytes());
        lump[24..28].copy_from_slice(&40u32.to_le_bytes());
        lump[28..32].copy_from_slice(&56u32.to_le_bytes());
        lump[32..36].copy_from_slice(&60u32.to_le_bytes());
        lump[36..40].copy_from_slice(&61u32.to_le_bytes());
        if embedded {
            lump.resize(62, 1u8);
            lump.extend_from_slice(&3u16.to_le_bytes());
            lump.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255]);
        } else {
            lump.resize(62, 1u8);
        }
        lump
    }

    #[test]
    fn wad3_uses_texture_embedded_palette_not_global_palette() {
        // 外部调色板索引 1 为灰蓝色，内嵌调色板索引 1 为纯绿。
        let global = [0u8, 0, 0, 255, 10, 20, 30, 255];
        let tex = decode_miptex(
            "test",
            &synthetic_miptex(true),
            &global,
            TextureKind::Opaque,
            Path::new("x"),
            true,
        )
        .expect("decode");
        assert_eq!(&tex.rgba[0..4], &[0, 255, 0, 255]);
    }

    #[test]
    fn wad2_falls_back_to_global_palette() {
        let global = [0u8, 0, 0, 255, 10, 20, 30, 255];
        let tex = decode_miptex(
            "test",
            &synthetic_miptex(false),
            &global,
            TextureKind::Opaque,
            Path::new("x"),
            false,
        )
        .expect("decode");
        assert_eq!(&tex.rgba[0..4], &[10, 20, 30, 255]);
    }
}
