//! GoldSrc 256 色调色板（`palette.lmp`）。

use std::path::Path;

use cs_types::AssetError;

/// 加载 768 字节 RGB 调色板；返回 256×RGBA，alpha 恒为 255。
pub fn load(path: &Path) -> Result<Vec<u8>, AssetError> {
    let raw = std::fs::read(path).map_err(|e| AssetError::io(path, &e))?;
    if raw.len() < 768 {
        return Err(AssetError::format(format!(
            "palette.lmp 过短（{} 字节）",
            raw.len()
        )));
    }
    let mut rgba = Vec::with_capacity(256 * 4);
    for i in 0..256 {
        rgba.push(raw[i * 3]);
        rgba.push(raw[i * 3 + 1]);
        rgba.push(raw[i * 3 + 2]);
        rgba.push(255);
    }
    Ok(rgba)
}

/// 不透明索引图转 RGBA。索引 255 与其它索引一样保持不透明。
pub fn index_to_rgba(index: &[u8], palette: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for &px in index {
        let o = (px as usize) * 4;
        if o + 3 < palette.len() {
            out.extend_from_slice(&palette[o..o + 4]);
        }
        else {
            out.extend_from_slice(&[255, 0, 255, 255]);
        }
    }
    out
}

/// 遮罩贴图转 RGBA：仅 `{` 类遮罩贴图把索引 255 作为透明色。
pub fn index_to_rgba_masked(index: &[u8], palette: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = index_to_rgba(index, palette, width, height);
    for (i, &px) in index.iter().enumerate() {
        if px == 255 {
            out[i * 4 + 3] = 0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Vec<u8> {
        let mut out = Vec::new();
        for i in 0..256u16 {
            out.extend_from_slice(&[i as u8, i as u8, i as u8, 255]);
        }
        out
    }

    #[test]
    fn opaque_palette_keeps_index_255_opaque() {
        let rgba = index_to_rgba(&[255, 1], &palette(), 2, 1);
        assert_eq!(rgba[3], 255);
        assert_eq!(rgba[7], 255);
    }

    #[test]
    fn masked_palette_only_clears_index_255() {
        let rgba = index_to_rgba_masked(&[255, 1], &palette(), 2, 1);
        assert_eq!(rgba[3], 0);
        assert_eq!(rgba[7], 255);
    }
}