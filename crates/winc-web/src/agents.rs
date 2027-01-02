//! `winc-server-*` 代理资产的加载、摘要校验与清单生成。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use winc_backend::remote::Program;

/// 发布流水线需要产出的六个代理目标（写法同 `xtask/src/server.rs` 的 `PROGRAMS`）。
pub const KNOWN_SYSTEMS: [&str; 6] = [
    "Linux-x86_64",
    "Linux-aarch64",
    "Darwin-x86_64",
    "Darwin-arm64",
    "Windows-x86_64",
    "Windows-aarch64",
];

/// 资产文件名前缀。
pub const PREFIX: &str = "winc-server-";
/// 清单文件名。
pub const MANIFEST_NAME: &str = "manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Manifest {
    agents: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ManifestEntry {
    system: String,
    file: String,
    size: u64,
    sha256: String,
}

/// 计算内容的小写十六进制 SHA-256。
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}

/// 从目录加载代理资产并生成 `Program` 列表。
///
/// 存在 `manifest.json` 时只加载清单列出的文件并校验字节数与 SHA-256；否则加载目录中所有
/// `winc-server-*` 文件并计算摘要。系统名取文件名去掉前缀后的部分（如 `Linux-x86_64`）。
///
/// # Errors
///
/// 目录不存在、清单或文件读取失败、摘要/大小不符、或者没有可用资产时返回说明。
pub fn load_programs(dir: &Path) -> Result<Vec<Program>, String> {
    if !dir.is_dir() {
        return Err(format!("代理资产目录不存在：{}", dir.display()));
    }
    let manifest_path = dir.join(MANIFEST_NAME);
    let mut programs = Vec::new();
    if manifest_path.is_file() {
        let text = std::fs::read_to_string(&manifest_path)
            .map_err(|error| format!("无法读取 {}：{error}", manifest_path.display()))?;
        let manifest: Manifest = serde_json::from_str(&text)
            .map_err(|error| format!("{} 格式错误：{error}", manifest_path.display()))?;
        for entry in manifest.agents {
            if entry.system.is_empty()
                || entry.file.contains('/')
                || entry.file.contains('\\')
                || entry.file == ".."
            {
                return Err(format!("清单中的条目无效：{}", entry.system));
            }
            let path = dir.join(&entry.file);
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("无法读取代理资产 {}：{error}", path.display()))?;
            if bytes.len() as u64 != entry.size {
                return Err(format!(
                    "代理资产 {} 大小不符：清单 {}，实际 {}",
                    entry.system,
                    entry.size,
                    bytes.len()
                ));
            }
            let digest = sha256_hex(&bytes);
            if !digest.eq_ignore_ascii_case(&entry.sha256) {
                return Err(format!(
                    "代理资产 {} 的 SHA-256 不符：清单 {}，实际 {}",
                    entry.system, entry.sha256, digest
                ));
            }
            programs.push(Program::with_content(entry.system, digest, bytes));
        }
        if programs.is_empty() {
            return Err(format!(
                "{} 中没有列出任何代理资产",
                manifest_path.display()
            ));
        }
    } else {
        let read_dir = std::fs::read_dir(dir)
            .map_err(|error| format!("无法读取目录 {}：{error}", dir.display()))?;
        for item in read_dir {
            let item = item.map_err(|error| format!("读取目录项失败：{error}"))?;
            let name = item.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Some(system) = name.strip_prefix(PREFIX) else {
                continue;
            };
            if system.is_empty() || !item.path().is_file() {
                continue;
            }
            let bytes = std::fs::read(item.path())
                .map_err(|error| format!("无法读取代理资产 {name}：{error}"))?;
            let digest = sha256_hex(&bytes);
            programs.push(Program::with_content(system.to_owned(), digest, bytes));
        }
        if programs.is_empty() {
            return Err(format!("目录 {} 中没有 {PREFIX}* 代理资产", dir.display()));
        }
    }
    programs.sort_by(|a, b| a.system.cmp(&b.system));
    Ok(programs)
}

/// 扫描目录中的 `winc-server-*` 文件并写出 `manifest.json`，返回清单路径。
///
/// # Errors
///
/// 目录不可读、没有资产或写入失败时返回说明。
pub fn write_manifest(dir: &Path) -> Result<PathBuf, String> {
    let read_dir = std::fs::read_dir(dir)
        .map_err(|error| format!("无法读取目录 {}：{error}", dir.display()))?;
    let mut entries = Vec::new();
    for item in read_dir {
        let item = item.map_err(|error| format!("读取目录项失败：{error}"))?;
        let name = item.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(system) = name.strip_prefix(PREFIX) else {
            continue;
        };
        if system.is_empty() || !item.path().is_file() {
            continue;
        }
        let bytes = std::fs::read(item.path())
            .map_err(|error| format!("无法读取代理资产 {name}：{error}"))?;
        entries.push(ManifestEntry {
            system: system.to_owned(),
            file: name.to_owned(),
            size: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
        });
    }
    if entries.is_empty() {
        return Err(format!("目录 {} 中没有 {PREFIX}* 代理资产", dir.display()));
    }
    entries.sort_by(|a, b| a.system.cmp(&b.system));
    let manifest = Manifest { agents: entries };
    let text = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("清单序列化失败：{error}"))?;
    let path = dir.join(MANIFEST_NAME);
    std::fs::write(&path, text).map_err(|error| format!("无法写入 {}：{error}", path.display()))?;
    Ok(path)
}

/// 在诊断信息中说明缺少哪些常用目标（不视为错误）。
pub fn missing_known_systems(programs: &[Program]) -> Vec<&'static str> {
    KNOWN_SYSTEMS
        .iter()
        .copied()
        .filter(|known| !programs.iter().any(|program| program.system == *known))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "winc-web-agents-{tag}-{}",
            crate::util::random_hex(8).unwrap()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn loads_assets_without_manifest() {
        let dir = temp_dir("plain");
        std::fs::write(dir.join("winc-server-Linux-x86_64"), b"hello").unwrap();
        std::fs::write(dir.join("README.txt"), b"ignored").unwrap();
        let programs = load_programs(&dir).unwrap();
        assert_eq!(programs.len(), 1);
        assert_eq!(programs[0].system, "Linux-x86_64");
        assert_eq!(programs[0].size, 5);
        assert_eq!(programs[0].digest, sha256_hex(b"hello"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_is_verified() {
        let dir = temp_dir("manifest");
        std::fs::write(dir.join("winc-server-Linux-x86_64"), b"hello").unwrap();
        let manifest_path = write_manifest(&dir).unwrap();
        assert!(manifest_path.exists());
        let programs = load_programs(&dir).unwrap();
        assert_eq!(programs.len(), 1);

        // 篡改资产内容后应校验失败
        std::fs::write(dir.join("winc-server-Linux-x86_64"), b"hellO").unwrap();
        let error = load_programs(&dir).unwrap_err();
        assert!(error.contains("SHA-256"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_directory_is_an_error() {
        assert!(load_programs(Path::new("/nonexistent/winc-web/agents")).is_err());
    }
}
