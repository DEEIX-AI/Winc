//! Git 差异标签的测试：准备差异失败时把原因交回界面线程；图片文件在各组中的比较。

use std::process::Command;

use winc_editor::FolderLinks;
use winc_editor::git::Git;
use winc_editor::shell::Shell;

use super::*;

impl App {
    /// 测试用：在 `root` 里给 `path` 准备差异失败（`Target::Open`）时，收下结果。
    pub(in crate::app) fn diff_failed_in(&mut self, root: &Path, path: &Path) {
        let _ = self.git.prepared.0.send(Prepared {
            root: root.into(),
            path: path.into(),
            oid: None,
            kind: DiffKind::Whole,
            target: Target::Open,
            view: Err("读不出来".into()),
        });
        self.poll_git_content();
    }
}

fn git_in(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "tester@example.com")
        .env("GIT_COMMITTER_NAME", "tester")
        .env("GIT_COMMITTER_EMAIL", "tester@example.com")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let data: Vec<u8> = (0..width * height).flat_map(|_| rgba).collect();
        writer.write_image_data(&data).unwrap();
    }
    out
}

fn local_git() -> Option<Git> {
    Git::find(&Shell::with_vars(std::env::vars_os().collect())).ok()
}

/// 图片文件在「更改」「暂存的更改」和整组比较中给出并排预览：左侧按组取 `HEAD` 或暂存区，
/// 右侧取工作区或暂存区；两侧相同时不算改动，删除后右侧为空。
#[test]
fn image_prepare_covers_staged_unstaged_and_whole() {
    let Some(git) = local_git() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git_in(root, &["init", "-q", "-b", "main"]);
    let path = root.join("icon.png");
    std::fs::write(&path, png(2, 2, [255, 0, 0, 255])).unwrap();
    git_in(root, &["add", "icon.png"]);
    git_in(root, &["commit", "-q", "-m", "first"]);
    let head = git_in(root, &["rev-parse", "HEAD"]);
    std::fs::write(&path, png(4, 3, [0, 0, 255, 255])).unwrap();
    let links = FolderLinks::default();

    // 整组：HEAD 与工作区。
    let view = prepare(
        &git,
        root,
        &path,
        None,
        Some(&head),
        DiffKind::Whole,
        &links,
        true,
    )
    .unwrap();
    let image = view.image.as_ref().expect("image diff");
    assert_eq!(image.old.picture.as_ref().unwrap().width, 2);
    assert_eq!(image.new.picture.as_ref().unwrap().width, 4);
    assert!(!image.same && !view.is_identical());
    assert_eq!(view.new.title, t!("git-diff-side-worktree"));
    assert!(view.new.path.is_none());

    // 「更改」：暂存区与工作区，暂存区里还是提交时的图片。
    let view = prepare(
        &git,
        root,
        &path,
        None,
        Some(&head),
        DiffKind::Unstaged,
        &links,
        true,
    )
    .unwrap();
    let image = view.image.as_ref().expect("image diff");
    assert_eq!(image.old.picture.as_ref().unwrap().width, 2);
    assert_eq!(image.new.picture.as_ref().unwrap().width, 4);
    assert_eq!(view.old.title, t!("git-diff-side-index"));
    assert_eq!(view.new.title, t!("git-diff-side-worktree"));

    // 暂存修改后，「暂存的更改」：HEAD 与暂存区，右侧只读。
    git_in(root, &["add", "icon.png"]);
    let view = prepare(
        &git,
        root,
        &path,
        None,
        Some(&head),
        DiffKind::Staged,
        &links,
        true,
    )
    .unwrap();
    let image = view.image.as_ref().expect("image diff");
    assert_eq!(image.old.picture.as_ref().unwrap().width, 2);
    assert_eq!(image.new.picture.as_ref().unwrap().width, 4);
    assert_eq!(view.old.title, format!("HEAD · {}", &head[..7]));
    assert_eq!(view.new.title, t!("git-diff-side-index"));
    assert!(view.new.path.is_none());

    // 内容与 HEAD 相同时不算改动；工作区删除文件后右侧为空。
    std::fs::write(&path, png(2, 2, [255, 0, 0, 255])).unwrap();
    let view = prepare(
        &git,
        root,
        &path,
        None,
        Some(&head),
        DiffKind::Whole,
        &links,
        true,
    )
    .unwrap();
    assert!(view.is_identical());
    std::fs::remove_file(&path).unwrap();
    let view = prepare(
        &git,
        root,
        &path,
        None,
        Some(&head),
        DiffKind::Whole,
        &links,
        true,
    )
    .unwrap();
    let image = view.image.as_ref().expect("image diff");
    assert!(view.new.missing);
    assert!(image.new.picture.is_none());
    assert_eq!(view.new.title, t!("git-diff-side-worktree-deleted"));
}
