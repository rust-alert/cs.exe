//! 构建身份：产品提交、Boost 固定修订与运行二进制 SHA-256。
//!
//! 报告必须能绑定到具体构建，避免不同提交的历史截图被混用。

/// 编译期产品提交（`CS_BUILD_SHA` 或 `git rev-parse HEAD`）。
pub const PRODUCT_COMMIT: &str = env!("CS_PRODUCT_COMMIT");
/// 兼容旧报告的字段名，值与 [`PRODUCT_COMMIT`] 相同。
pub const PRODUCT_SHA: &str = PRODUCT_COMMIT;
/// 编译时工作树是否存在已跟踪修改或未忽略的新文件（`"true"` / `"false"`）。
pub const WORKTREE_DIRTY: &str = env!("CS_WORKTREE_DIRTY");
/// 构建时实际读取的已跟踪源码树 SHA-256（包含未提交内容）。
pub const SOURCE_TREE_SHA256: &str = env!("CS_SOURCE_TREE_SHA256");
/// 构建时 `Cargo.lock` 内容 SHA-256。
pub const CARGO_LOCK_SHA256: &str = env!("CS_CARGO_LOCK_SHA256");
/// 编译期 Boost 固定修订（取自工作区 `Cargo.toml` 的 sparkle 依赖）。
pub const BOOST_REV: &str = env!("CS_BOOST_REV");
/// 编译期启用的产品特性。
pub const FEATURES: &str = env!("CS_FEATURES");
/// 编译目标三元组。
pub const TARGET: &str = env!("CS_TARGET");
/// 构建时使用的 rustc 版本。
pub const RUSTC_VERSION: &str = env!("CS_RUSTC_VERSION");

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
    0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
    0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
    0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
    0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
    0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

/// 标准 SHA-256，返回小写十六进制字符串。
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let j = i * 4;
            *word = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

/// 当前可执行文件的 SHA-256；读取失败时返回 `None`。
pub fn current_binary_sha256() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let bytes = std::fs::read(exe).ok()?;
    Some(sha256_hex(&bytes))
}

/// 构建身份 JSON 对象（不带外层键名）。
pub fn build_identity_json() -> String {
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let binary = current_binary_sha256().unwrap_or_else(|| "unknown".to_string());
    format!(
        "{{\"product_sha\":\"{}\",\"product_commit\":\"{}\",\"worktree_dirty\":{},\"source_tree_sha256\":\"{}\",\"cargo_lock_sha256\":\"{}\",\"boost_rev\":\"{}\",\"features\":\"{}\",\"target\":\"{}\",\"rustc_version\":\"{}\",\"binary_sha256\":\"{}\",\"binary\":\"{}\"}}",
        super::json_escape(PRODUCT_COMMIT),
        super::json_escape(PRODUCT_COMMIT),
        WORKTREE_DIRTY == "true",
        super::json_escape(SOURCE_TREE_SHA256),
        super::json_escape(CARGO_LOCK_SHA256),
        super::json_escape(BOOST_REV),
        super::json_escape(FEATURES),
        super::json_escape(TARGET),
        super::json_escape(RUSTC_VERSION),
        binary,
        super::json_escape(&exe)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn build_identity_reports_non_empty_sha_and_boost_rev() {
        let json = build_identity_json();
        assert!(json.contains("\"product_sha\":\""), "{json}");
        assert!(json.contains("\"product_commit\":\""), "{json}");
        assert!(json.contains("\"worktree_dirty\":"), "{json}");
        assert!(json.contains("\"source_tree_sha256\":\""), "{json}");
        assert!(json.contains("\"cargo_lock_sha256\":\""), "{json}");
        assert!(json.contains("\"boost_rev\":\""), "{json}");
        assert!(json.contains("\"features\":\""), "{json}");
        assert!(json.contains("\"target\":\""), "{json}");
        assert!(json.contains("\"rustc_version\":\""), "{json}");
        assert_ne!(PRODUCT_COMMIT, "unknown");
        assert_eq!(SOURCE_TREE_SHA256.len(), 64, "source tree digest: {SOURCE_TREE_SHA256}");
        assert_eq!(CARGO_LOCK_SHA256.len(), 64, "lock digest: {CARGO_LOCK_SHA256}");
        assert_eq!(BOOST_REV.len(), 40, "boost rev should be full sha: {BOOST_REV}");
        assert_ne!(RUSTC_VERSION, "unknown");
    }
}
