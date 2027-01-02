//! 网关内共用的小工具：系统随机数、常量时间比较。

use std::io::{self, Read};

/// 从操作系统读取 `len` 字节随机数。
///
/// 网关只部署在 Linux 上，直接读 `/dev/urandom`，不引入额外的随机数依赖。
///
/// # Errors
///
/// 无法打开或读取 `/dev/urandom` 时返回错误。
pub fn random_bytes(len: usize) -> io::Result<Vec<u8>> {
    let mut file = std::fs::File::open("/dev/urandom")?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

/// 返回 `len` 字节的随机数的小写十六进制字符串。
///
/// # Errors
///
/// 同 [`random_bytes`]。
pub fn random_hex(len: usize) -> io::Result<String> {
    Ok(hex::encode(random_bytes(len)?))
}

/// 比较两个字节串，耗时与内容无关（长度不同时仍比较最小长度并返回假）。
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_hex_has_expected_length_and_differs() {
        let a = random_hex(16).unwrap();
        let b = random_hex(16).unwrap();
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }

    #[test]
    fn constant_time_eq_compares_content() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
