//! `programs` 的测试：清单、下载地址、缓存的清理和取出的程序的核对。

use super::*;

#[test]
fn only_files_named_after_a_system_are_server_programs() {
    for name in ["Linux-x86_64", "Linux-aarch64", "Darwin-arm64"] {
        assert!(is_system(name), "{name}");
    }
    // 构建目录中带哈希后缀的文件、调试信息和其他附属文件。
    for name in [
        "",
        "0a1b2c3d4e5f6071",
        "Linux-x86_64.d",
        "Linux-",
        "-x86_64",
        "a-b-c",
    ] {
        assert!(!is_system(name), "{name}");
    }
}

/// 清单逐项写出系统、字节数和 SHA-256；有一项写错时整个清单无效，不会只用其中一部分。
#[test]
fn the_manifest_lists_every_server_or_none() {
    let (a, b) = ("a".repeat(64), "0123456789abcdef".repeat(4));
    let listed = parse_manifest(&format!("Linux-x86_64:2840:{a}\n Darwin-arm64:17:{b}"));
    assert_eq!(listed.len(), 2);
    assert_eq!(
        (listed[1].system.as_str(), listed[1].size),
        ("Darwin-arm64", 17)
    );
    assert_eq!(listed[1].digest(), "0123456789abcdef");
    for wrong in ["x", ":1:", "Linux-x86_64:big:", "Linux-x86_64:1:ABC"] {
        assert!(parse_manifest(&format!("Darwin-arm64:17:{b} {wrong}")).is_empty());
    }
}

#[test]
fn servers_are_downloaded_from_the_update_channel() {
    let version = winc_version::VERSION;
    assert_eq!(
        server_url("beta=https://winc.si/releases/beta/", "Linux-x86_64").as_deref(),
        Some(format!("https://winc.si/releases/beta/winc-server-{version}-Linux-x86_64").as_str())
    );
    assert_eq!(server_url("", "Linux-x86_64"), None);
}

/// 安装位置或缓存中的程序要与清单相符才用：字节数和 SHA-256 都核对。
#[test]
fn a_program_is_used_only_when_it_matches_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("winc-server-Linux-x86_64");
    std::fs::write(&path, b"server").unwrap();
    let listed = Listed {
        system: "Linux-x86_64".to_owned(),
        size: 6,
        sha256: sha256(b"server"),
    };
    assert_eq!(read(&path, &listed).as_deref(), Some(&b"server"[..]));
    std::fs::write(&path, b"sErver").unwrap();
    assert_eq!(read(&path, &listed), None);
}

/// 更新以后删除缓存中旧版本的程序，清单中各个程序的目录和名字不是摘要的内容保留。
#[test]
fn the_cache_keeps_only_the_listed_versions() {
    let root = tempfile::tempdir().unwrap();
    let listed = parse_manifest(&format!("Linux-x86_64:1:{}", "c".repeat(64)));
    for name in ["cccccccccccccccc", "aaaaaaaaaaaaaaaa", "notes"] {
        std::fs::create_dir(root.path().join(name)).unwrap();
    }
    prune(root.path(), &listed);
    let mut left: Vec<String> = (std::fs::read_dir(root.path()).unwrap())
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["cccccccccccccccc", "notes"]);
}
