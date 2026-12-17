//! 一个文件的并排差异：两个版本之间，或某个版本与工作区之间；以及读取各版本文字的公共部分。
//!
//! 这些函数运行 `git` 或读取磁盘，都在后台线程调用。

use winc_editor::diff_view::ImageSide;
use winc_editor::git::VersionContent;

use super::*;
use crate::app::git::image::{self, IMAGE_LIMIT};
use crate::app::git::merge::MergeReview;

/// 日志里一个文件打开成的视图。
pub(in crate::app) enum Prepared {
    /// 两个版本之间的并排差异。
    Diff(Box<DiffView>),
    /// 合并提交里两个父提交都改过的文件：三栏审阅，以及放不下三栏时显示的两栏差异。
    Review(Box<DiffView>, Box<MergeReview>),
}

/// 在后台准备日志里 `source` 打开的第 `file` 个文件。
///
/// 合并提交里合并结果既不同于第一个父提交、也不同于第二个父提交的文件给出三栏审阅；其余文件
/// （以及读不到、二进制、超大的文件）仍是两栏差异。
pub(in crate::app) fn prepare_log_file(
    git: &Git,
    source: &LogDiffSource,
    file: usize,
    indent_heuristic: bool,
) -> Result<Prepared, String> {
    let (old, new) = source.revs(file);
    let file = &source.files[file];
    if source.worktree {
        let from = file.from.as_deref().unwrap_or(&file.path);
        let view = local_diff(
            git,
            &source.root,
            old.unwrap_or_default(),
            from,
            &file.path,
            indent_heuristic,
        )?;
        return Ok(Prepared::Diff(Box::new(view)));
    }
    let view = commit_diff(git, &source.root, old, new, file, indent_heuristic)?;
    Ok(match merge_review(git, source, file) {
        Some(review) => Prepared::Review(Box::new(view), Box::new(review)),
        None => Prepared::Diff(Box::new(view)),
    })
}

/// 合并提交里 `file` 的审阅内容：结果是合并提交中的版本，两侧是两个父提交的版本。
///
/// 不是恰有两个父提交的合并，或者结果与某一侧相同时返回 `None`：那样的文件只被一侧改过，两栏
/// 差异已经说明问题。读不到、二进制、超过 [`LARGE_FILE`] 时同样返回 `None`，由两栏差异给出
/// 原因。
fn merge_review(git: &Git, source: &LogDiffSource, file: &CommitFile) -> Option<MergeReview> {
    if !source.merge {
        return None;
    }
    let cancel = Cancel::default();
    let first = source.old.clone()?;
    let second = git
        .resolve_revision(&source.root, &format!("{}^2", source.new), &cancel)
        .ok()?;
    let from = file.from.clone().unwrap_or_else(|| file.path.clone());
    let wanted = [
        (first.as_str(), from.as_path()),
        (source.new.as_str(), file.path.as_path()),
        (second.as_str(), from.as_path()),
    ];
    let contents = git
        .contents_at(&source.root, &wanted, LARGE_FILE, &cancel)
        .ok()?;
    let name = winc_editor::display_name(&file.path);
    let texts: Vec<String> = contents
        .into_iter()
        .map(|content| stored_text(content, &name).ok().flatten())
        .collect::<Option<Vec<String>>>()?;
    let [first_side, result, second_side] = <[String; 3]>::try_from(texts).ok()?;
    if first_side == result || second_side == result {
        return None;
    }
    Some(MergeReview {
        root: source.root.clone(),
        oid: source.new.clone(),
        path: file.path.clone(),
        from,
        parents: [first, second],
        texts: [first_side, second_side],
    })
}

/// 读取文件 `path` 在版本 `rev` 中的文字；该版本中没有这个文件时为 `None`。
///
/// 读取失败、超过 [`LARGE_FILE`] 或是二进制内容时返回说明原因的文字，`name` 为其中的文件名。
/// 运行 `git`，应在后台线程调用。
pub(in crate::app) fn revision_text(
    git: &Git,
    (root, rev, path): (&Path, &str, &Path),
    name: &str,
    cancel: &Cancel,
) -> Result<Option<String>, String> {
    let bytes = git
        .content_at(root, rev, path, cancel)
        .map_err(|e| t!("git-read-file-failed", name = name, error = e))?;
    bytes.map(|b| checked_text(&b, name)).transpose()
}

/// 读取工作区中的文件 `path` 的文字；限制同 [`revision_text`]。读取磁盘，应在后台线程调用。
pub(in crate::app) fn worktree_text(path: &Path, name: &str) -> Result<String, String> {
    let bytes = winc_backend::fs::read(path)
        .map_err(|e| t!("git-read-file-failed", name = name, error = e.to_string()))?;
    checked_text(&bytes, name)
}

/// 把文件内容 `bytes` 解码为文字；超过 [`LARGE_FILE`] 或是二进制内容时返回说明原因的文字。
fn checked_text(bytes: &[u8], name: &str) -> Result<String, String> {
    if bytes.len() as u64 > LARGE_FILE {
        return Err(t!("git-diff-too-large", name = name));
    }
    if looks_binary(bytes) {
        return Err(t!("git-diff-binary", name = name));
    }
    Ok(decode_unknown(bytes).0)
}

/// 在后台准备一个文件在两个版本之间的差异，见 [`commit_diffs`]。
pub(in crate::app) fn commit_diff(
    git: &Git,
    root: &Path,
    old_rev: Option<&str>,
    new_rev: &str,
    file: &CommitFile,
    indent_heuristic: bool,
) -> Result<DiffView, String> {
    if winc_preview::image::is_image(&file.path) {
        return image_commit_diff(git, root, old_rev, new_rev, file, indent_heuristic);
    }
    let mut view = Err(t!("git-run-failed").to_owned());
    let files = std::slice::from_ref(file);
    commit_diffs(
        git,
        root,
        (old_rev, new_rev),
        files,
        indent_heuristic,
        &Cancel::default(),
        |_, v| view = v,
    );
    view
}

/// 在后台准备 `files` 中各文件在两个版本之间的差异，按顺序每准备好一个交给 `each`。
///
/// 左侧为 `old` 中的版本（重命名的文件取旧路径；`None` 表示根提交之前，内容为空），右侧为
/// `new` 中的版本。两侧都取仓库中保存的内容（[`Git::contents_at`]），不套用检出时的转换，同
/// `git show`；全部文件的读取只启动少数几个 `git`。读取失败时每个文件都得到失败的原因；
/// 超过 [`LARGE_FILE`] 或是二进制内容的文件得到说明原因的文字。运行 `git`，应在后台线程调用。
pub(in crate::app) fn commit_diffs(
    git: &Git,
    root: &Path,
    (old, new): (Option<&str>, &str),
    files: &[CommitFile],
    indent_heuristic: bool,
    cancel: &Cancel,
    mut each: impl FnMut(&CommitFile, Result<DiffView, String>),
) {
    let old_path = |file: &CommitFile| file.from.clone().unwrap_or_else(|| file.path.clone());
    let mut views: Vec<Option<Result<DiffView, String>>> = (0..files.len()).map(|_| None).collect();
    // 图片文件单独读取并解码为并排预览；文字文件仍按原来的方式批量读取、比较。
    let image_indices: Vec<usize> = (files.iter())
        .enumerate()
        .filter(|(_, file)| winc_preview::image::is_image(&file.path))
        .map(|(i, _)| i)
        .collect();
    if !image_indices.is_empty() {
        let from_paths: Vec<PathBuf> = (image_indices.iter())
            .map(|&i| old_path(&files[i]))
            .collect();
        let mut wanted: Vec<(&str, &Path)> = Vec::with_capacity(image_indices.len() * 2);
        for (k, &i) in image_indices.iter().enumerate() {
            if let Some(old) = old {
                wanted.push((old, from_paths[k].as_path()));
            }
            wanted.push((new, files[i].path.as_path()));
        }
        match git.contents_at(root, &wanted, IMAGE_LIMIT, cancel) {
            Ok(contents) => {
                let mut contents = contents.into_iter();
                for &i in &image_indices {
                    let old_content = match old {
                        Some(_) => contents.next().unwrap_or_default(),
                        None => VersionContent::Absent,
                    };
                    let new_content = contents.next().unwrap_or_default();
                    views[i] = Some(image_revisions_view(
                        (old, new),
                        &files[i],
                        (old_content, new_content),
                        indent_heuristic,
                    ));
                }
            }
            Err(e) => {
                for &i in &image_indices {
                    let name = winc_editor::display_name(&files[i].path);
                    views[i] = Some(Err(t!("git-read-file-failed", name = &*name, error = &*e)));
                }
            }
        }
    }
    let text_indices: Vec<usize> = (0..files.len()).filter(|i| views[*i].is_none()).collect();
    if !text_indices.is_empty() {
        let text_files: Vec<&CommitFile> = text_indices.iter().map(|&i| &files[i]).collect();
        let paths: Vec<(PathBuf, PathBuf)> = (text_files.iter())
            .map(|f| (old_path(f), f.path.clone()))
            .collect();
        let mut wanted: Vec<(&str, &Path)> = Vec::with_capacity(text_files.len() * 2);
        for (from, to) in &paths {
            if let Some(old) = old {
                wanted.push((old, from));
            }
            wanted.push((new, to));
        }
        let read = git.contents_at(root, &wanted, LARGE_FILE, cancel);
        match read {
            Ok(contents) => {
                let mut contents = contents.into_iter();
                for (k, file) in text_files.iter().enumerate() {
                    let name = winc_editor::display_name(&file.path).into_owned();
                    let old_text = match old {
                        Some(_) => stored_text(contents.next().unwrap_or_default(), &name),
                        None => Ok(None),
                    };
                    let new_text = stored_text(contents.next().unwrap_or_default(), &name);
                    let view = old_text.and_then(|old_text| {
                        let new_text = new_text?;
                        Ok(revisions_view(
                            root,
                            (old, new),
                            (&paths[k].0, file),
                            (old_text, new_text),
                            indent_heuristic,
                        ))
                    });
                    views[text_indices[k]] = Some(view);
                }
            }
            Err(e) => {
                for &i in &text_indices {
                    let name = winc_editor::display_name(&files[i].path);
                    views[i] = Some(Err(t!("git-read-file-failed", name = &*name, error = &*e)));
                }
            }
        }
    }
    for (i, file) in files.iter().enumerate() {
        if let Some(view) = views[i].take() {
            each(file, view);
        }
    }
}

/// 把批量读到的一个版本解码为文字：没有该文件时为 `None`；超过 [`LARGE_FILE`] 或是二进制
/// 内容时返回说明原因的文字。
fn stored_text(content: VersionContent, name: &str) -> Result<Option<String>, String> {
    match content {
        VersionContent::Absent => Ok(None),
        VersionContent::TooLarge(_) => Err(t!("git-diff-too-large", name = name)),
        VersionContent::Bytes(bytes) => checked_text(&bytes, name).map(Some),
    }
}

/// 两个版本之间的差异：左侧为 `old` 中的 `from`（`None` 表示根提交之前），右侧为 `new` 中的
/// 文件 `file.path`；`texts` 是两侧的文字，该版本中没有这个文件时为 `None`。
fn revisions_view(
    root: &Path,
    (old, new): (Option<&str>, &str),
    (from, file): (&Path, &CommitFile),
    (old_text, new_text): (Option<String>, Option<String>),
    indent_heuristic: bool,
) -> DiffView {
    let name = winc_editor::display_name(&file.path);
    let language = winc_syntax::detect(&name);
    let side_title = |oid: Option<&str>, present: bool| match (oid, present) {
        (Some(oid), true) => short(oid).to_owned(),
        (Some(oid), false) => t!("git-diff-side-commit-missing", commit = short(oid)),
        (None, _) => t!("git-diff-side-before-root").to_owned(),
    };
    let blame = |rev: &str, path: &Path| BlameSource {
        root: root.to_path_buf(),
        path: path.to_path_buf(),
        rev: Some(rev.to_owned()),
    };
    let mut old_side = DiffSide::new(
        side_title(old, old_text.is_some()),
        old_text.as_deref().unwrap_or(""),
        None,
        language,
    )
    .with_missing(old.is_some() && old_text.is_none());
    if let Some(rev) = old {
        old_side = old_side.with_blame(blame(rev, from));
    }
    let mut view = DiffView::new_with(
        old_side,
        DiffSide::new(
            side_title(Some(new), new_text.is_some()),
            new_text.as_deref().unwrap_or(""),
            None,
            language,
        )
        .with_missing(new_text.is_none())
        .with_blame(blame(new, &file.path)),
        indent_heuristic,
    );
    view.snapshot_path = Some(file.path.clone());
    view
}

/// 读取工作区中的文件 `path` 的文字；文件不存在时为 `None`，其余限制同 [`revision_text`]。
fn optional_worktree_text(path: &Path, name: &str) -> Result<Option<String>, String> {
    match winc_backend::fs::read(path) {
        Ok(bytes) => checked_text(&bytes, name).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(t!(
            "git-read-file-failed",
            name = name,
            error = e.to_string()
        )),
    }
}

/// 文件 `path` 在版本 `rev` 里（重命名时为 `from`）与工作区里的并排差异：左边是该版本，右边是
/// 磁盘上的内容（文件存在时可直接编辑）。
pub(super) fn local_diff(
    git: &Git,
    root: &Path,
    rev: &str,
    from: &Path,
    path: &Path,
    indent_heuristic: bool,
) -> Result<DiffView, String> {
    if winc_preview::image::is_image(path) {
        return image_local_diff(git, root, rev, from, path, indent_heuristic);
    }
    let name = winc_editor::display_name(path).into_owned();
    let old = revision_text(git, (root, rev, from), &name, &Cancel::default())?;
    let new = optional_worktree_text(path, &name)?;
    let language = winc_syntax::detect(&name);
    let old_title = match old {
        Some(_) => short(rev).to_owned(),
        None => t!("git-diff-side-commit-missing", commit = short(rev)),
    };
    let (new_title, editable) = match &new {
        Some(_) => (t!("git-diff-side-worktree"), Some(path.to_path_buf())),
        None => (t!("git-diff-side-worktree-deleted"), None),
    };
    let blame = |rev: Option<&str>, blame_path: &Path| BlameSource {
        root: root.to_path_buf(),
        path: blame_path.to_path_buf(),
        rev: rev.map(str::to_owned),
    };
    let mut right = DiffSide::new(new_title, new.as_deref().unwrap_or(""), editable, language)
        .with_missing(new.is_none());
    if new.is_some() {
        right = right.with_blame(blame(None, path));
    }
    let mut view = DiffView::new_with(
        DiffSide::new(old_title, old.as_deref().unwrap_or(""), None, language)
            .with_missing(old.is_none())
            .with_blame(blame(Some(rev), from)),
        right,
        indent_heuristic,
    );
    view.snapshot_path = Some(path.to_path_buf());
    Ok(view)
}

/// 把仓库中读到的一个版本转成图片差异的一侧：该版本中没有这个文件时为空，超过大小上限时
/// 返回说明原因的文字。
fn image_side(content: VersionContent, name: &str) -> Result<ImageSide, String> {
    match content {
        VersionContent::Absent => image::side_from_bytes(None, name),
        VersionContent::TooLarge(_) => Err(t!("git-diff-too-large", name = name)),
        VersionContent::Bytes(bytes) => image::side_from_bytes(Some(&bytes), name),
    }
}

/// 由两个版本的内容构造图片差异视图：左侧为 `old` 中的版本（重命名的文件取旧路径；`None`
/// 表示根提交之前），右侧为 `new` 中的版本。
fn image_revisions_view(
    (old, new): (Option<&str>, &str),
    file: &CommitFile,
    (old_content, new_content): (VersionContent, VersionContent),
    indent_heuristic: bool,
) -> Result<DiffView, String> {
    let name = winc_editor::display_name(&file.path).into_owned();
    let same = old_content == new_content;
    let old_present = !matches!(old_content, VersionContent::Absent);
    let new_present = !matches!(new_content, VersionContent::Absent);
    let side_title = |oid: Option<&str>, present: bool| match (oid, present) {
        (Some(oid), true) => short(oid).to_owned(),
        (Some(oid), false) => t!("git-diff-side-commit-missing", commit = short(oid)),
        (None, _) => t!("git-diff-side-before-root").to_owned(),
    };
    let old_title = side_title(old, old_present);
    let new_title = side_title(Some(new), new_present);
    let old_image = image_side(old_content, &name)?;
    let new_image = image_side(new_content, &name)?;
    let language = winc_syntax::detect(&name);
    let old = DiffSide::new(old_title, "", None, language).with_missing(!old_present);
    let new = DiffSide::new(new_title, "", None, language).with_missing(!new_present);
    let mut view = image::diff_view(old, new, old_image, new_image, same, indent_heuristic);
    view.snapshot_path = Some(file.path.clone());
    Ok(view)
}

/// 在后台准备一个图片文件在两个版本之间的并排预览：左侧为 `old_rev` 中的版本（重命名的文件
/// 取旧路径；`None` 表示根提交之前），右侧为 `new_rev` 中的版本。
fn image_commit_diff(
    git: &Git,
    root: &Path,
    old_rev: Option<&str>,
    new_rev: &str,
    file: &CommitFile,
    indent_heuristic: bool,
) -> Result<DiffView, String> {
    let name = winc_editor::display_name(&file.path).into_owned();
    let old_path = file.from.clone().unwrap_or_else(|| file.path.clone());
    let mut wanted: Vec<(&str, &Path)> = Vec::with_capacity(2);
    if let Some(old) = old_rev {
        wanted.push((old, old_path.as_path()));
    }
    wanted.push((new_rev, file.path.as_path()));
    let mut contents = git
        .contents_at(root, &wanted, IMAGE_LIMIT, &Cancel::default())
        .map_err(|e| t!("git-read-file-failed", name = name.as_str(), error = e))?
        .into_iter();
    let old_content = match old_rev {
        Some(_) => contents.next().unwrap_or_default(),
        None => VersionContent::Absent,
    };
    let new_content = contents.next().unwrap_or_default();
    image_revisions_view(
        (old_rev, new_rev),
        file,
        (old_content, new_content),
        indent_heuristic,
    )
}

/// 文件 `path`（重命名时旧路径为 `from`）在版本 `rev` 里与工作区中的图片的并排预览：左侧是
/// 该版本，右侧是磁盘上的图片（文件不存在时为空）。
fn image_local_diff(
    git: &Git,
    root: &Path,
    rev: &str,
    from: &Path,
    path: &Path,
    indent_heuristic: bool,
) -> Result<DiffView, String> {
    let name = winc_editor::display_name(path).into_owned();
    let mut contents = git
        .contents_at(root, &[(rev, from)], IMAGE_LIMIT, &Cancel::default())
        .map_err(|e| t!("git-read-file-failed", name = name.as_str(), error = e))?
        .into_iter();
    let old_content = contents.next().unwrap_or_default();
    let old_present = !matches!(old_content, VersionContent::Absent);
    let new_content = match winc_backend::fs::read(path) {
        Ok(bytes) if bytes.len() as u64 > IMAGE_LIMIT => {
            return Err(t!("git-diff-too-large", name = name.as_str()));
        }
        Ok(bytes) => VersionContent::Bytes(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => VersionContent::Absent,
        Err(e) => {
            return Err(t!(
                "git-read-file-failed",
                name = name.as_str(),
                error = e.to_string()
            ));
        }
    };
    let same = old_content == new_content;
    let new_present = !matches!(new_content, VersionContent::Absent);
    let old_title = if old_present {
        short(rev).to_owned()
    } else {
        t!("git-diff-side-commit-missing", commit = short(rev))
    };
    let new_title = if new_present {
        t!("git-diff-side-worktree").to_owned()
    } else {
        t!("git-diff-side-worktree-deleted").to_owned()
    };
    let old_image = image_side(old_content, &name)?;
    let new_image = image_side(new_content, &name)?;
    let language = winc_syntax::detect(&name);
    let old = DiffSide::new(old_title, "", None, language).with_missing(!old_present);
    let new = DiffSide::new(new_title, "", None, language).with_missing(!new_present);
    let mut view = image::diff_view(old, new, old_image, new_image, same, indent_heuristic);
    view.snapshot_path = Some(path.to_path_buf());
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use winc_editor::git::Change;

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

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        git_in(dir.path(), &["init", "-q", "-b", "main"]);
        dir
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
        Git::find(&winc_editor::shell::Shell::with_vars(
            std::env::vars_os().collect(),
        ))
        .ok()
    }

    fn file(path: &Path) -> CommitFile {
        CommitFile {
            path: path.to_path_buf(),
            from: None,
            change: Change::Modified,
            lines: None,
        }
    }

    #[test]
    fn image_diffs_carry_both_previews() {
        let Some(git) = local_git() else {
            return;
        };
        let dir = repo();
        let root = dir.path();
        let path = root.join("icon.png");
        std::fs::write(&path, png(2, 2, [255, 0, 0, 255])).unwrap();
        git_in(root, &["add", "icon.png"]);
        git_in(root, &["commit", "-q", "-m", "first"]);
        let first = git_in(root, &["rev-parse", "HEAD"]);
        std::fs::write(&path, png(4, 3, [0, 0, 255, 255])).unwrap();
        git_in(root, &["add", "icon.png"]);
        git_in(root, &["commit", "-q", "-m", "second"]);
        let second = git_in(root, &["rev-parse", "HEAD"]);

        // 两个版本之间：左右各是修改前后的图片。
        let view = commit_diff(&git, root, Some(&first), &second, &file(&path), true).unwrap();
        let image = view.image.as_ref().expect("image diff");
        assert!(!image.same);
        let old = image.old.picture.as_ref().expect("old picture");
        let new = image.new.picture.as_ref().expect("new picture");
        assert_eq!((old.width, old.height), (2, 2));
        assert_eq!((new.width, new.height), (4, 3));
        assert_eq!(view.old.title, &first[..7]);
        assert_eq!(view.new.title, &second[..7]);
        assert!(view.hunks.is_empty());
        assert!(!view.is_identical());

        // 根提交中的新图片：左侧没有这个文件。
        let view = commit_diff(&git, root, None, &first, &file(&path), true).unwrap();
        let image = view.image.as_ref().expect("image diff");
        assert!(view.old.missing);
        assert!(image.old.picture.is_none());
        assert!(image.new.picture.is_some());
        assert_eq!(view.old.title, t!("git-diff-side-before-root"));

        // 版本与工作区之间：右侧随磁盘上的图片变化，删除后为空。
        std::fs::write(&path, png(3, 3, [0, 0, 255, 255])).unwrap();
        let view = local_diff(&git, root, &second, &path, &path, true).unwrap();
        let image = view.image.as_ref().expect("image diff");
        assert_eq!(image.old.picture.as_ref().unwrap().width, 4);
        assert_eq!(image.new.picture.as_ref().unwrap().width, 3);
        assert_eq!(view.new.title, t!("git-diff-side-worktree"));
        std::fs::remove_file(&path).unwrap();
        let view = local_diff(&git, root, &second, &path, &path, true).unwrap();
        let image = view.image.as_ref().expect("image diff");
        assert!(view.new.missing);
        assert!(image.new.picture.is_none());
        assert_eq!(view.new.title, t!("git-diff-side-worktree-deleted"));

        // 损坏的图片：保留解码失败的原因，另一侧仍可正常显示。
        std::fs::write(&path, b"not a png").unwrap();
        let view = local_diff(&git, root, &second, &path, &path, true).unwrap();
        let image = view.image.as_ref().expect("image diff");
        assert!(image.old.picture.is_some());
        assert!(image.new.picture.is_none());
        assert!(image.new.error.is_some());
    }
}
