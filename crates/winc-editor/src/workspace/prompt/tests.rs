//! 整理提示词的测试：代码块的围栏、跳过的文件、符号链接、旧编码和未保存的内容。

use super::*;

/// 返回本测试独用的空目录。
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("winc-prompt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn file(dir: &Path, name: &str) -> PromptFile {
    PromptFile {
        path: dir.join(name),
        name: name.to_owned(),
        unsaved: None,
    }
}

/// 按打开文件的规则识别编码：GBK 的文件解码为文字，与编辑器中显示的相同。
#[test]
fn legacy_encodings_are_decoded_like_opened_files() {
    let dir = scratch("gbk");
    // 「中文注释」的 GBK 编码。
    let gbk = [0xD6, 0xD0, 0xCE, 0xC4, 0xD7, 0xA2, 0xCA, 0xCD];
    std::fs::write(dir.join("a.c"), [b"// ".as_slice(), &gbk, b"\n"].concat()).unwrap();
    let out = prompt(vec![file(&dir, "a.c")]);
    assert_eq!(out.text, "File: a.c\n```c\n// 中文注释\n```\n\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 有未保存修改的文件用编辑器中的内容，不读磁盘。
#[test]
fn unsaved_text_is_used_instead_of_the_file() {
    let dir = scratch("unsaved");
    std::fs::write(dir.join("a.rs"), "old\n").unwrap();
    let mut a = file(&dir, "a.rs");
    a.unsaved = Some(Rope::from_str("new\n"));
    assert_eq!(prompt(vec![a]).text, "File: a.rs\n```rs\nnew\n```\n\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 累计超过上限时，之后放不下的文件跳过，已写入的保留。
#[test]
fn files_past_the_total_budget_are_skipped() {
    let dir = scratch("budget");
    let half = "x".repeat(MAX_PROMPT_BYTES / 2);
    for name in ["a.txt", "b.txt"] {
        std::fs::write(dir.join(name), &half).unwrap();
    }
    let out = prompt(vec![file(&dir, "a.txt"), file(&dir, "b.txt")]);
    assert!(out.text.starts_with("File: a.txt\n"));
    assert!(out.text.len() <= MAX_PROMPT_BYTES);
    assert_eq!(out.skipped, 1);
    std::fs::remove_dir_all(&dir).unwrap();
}
