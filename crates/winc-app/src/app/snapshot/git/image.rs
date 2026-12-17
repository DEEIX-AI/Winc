//! 图片差异的测试：从 Git 日志点开图片文件时，左右两栏分别显示修改前后的图片。

use crate::app::git::combined::Body;
use crate::app::git::log::LogTarget;

use super::*;
use winc_i18n::t;

/// 生成 `width`×`height` 的单色 RGBA PNG。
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

/// 在 `dir` 中提交一次 `icon.png` 的改动。
fn commit_icon(dir: &Path, message: &str) {
    git_in(dir, &["add", "icon.png"]);
    git_in(
        dir,
        &[
            "-c",
            "user.name=tester",
            "-c",
            "user.email=tester@example.com",
            "commit",
            "-q",
            "-m",
            message,
        ],
    );
}

/// 建一个两次提交都改动了 `icon.png` 的仓库，打开 Git 日志并选中较新的提交。
///
/// 返回界面与仓库目录；`git` 不可用时返回 `None`。
fn image_log_app(name: &str, dark: bool) -> Option<(App, PathBuf)> {
    let dir = search_folder(name);
    git_in(&dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("icon.png"), png(4, 3, [255, 0, 0, 255])).unwrap();
    commit_icon(&dir, "add icon");
    std::fs::write(dir.join("icon.png"), png(6, 5, [0, 0, 255, 255])).unwrap();
    commit_icon(&dir, "resize icon");

    let mut app = app_with(&dir, dark);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return None;
    }
    assert!(app.run_action(Action::GitShowLog));
    paint(&mut app);
    app.press_log(LogTarget::Row(0));
    paint(&mut app);
    let root = app.editor.root().unwrap().to_path_buf();
    Some((app, root))
}

/// 轮询 Git 的后台结果，直到 `done` 成立；超过 5 秒时 panic。
fn wait_git(app: &mut App, done: impl Fn(&App) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !done(app) {
        assert!(std::time::Instant::now() < deadline, "等待图片差异超时");
        app.poll_git();
        app.poll_log();
        app.poll_combined();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// 在日志里打开第 `file` 个文件，等到差异标签显示带图片差异的视图。
fn open_image_file(app: &mut App, file: usize) {
    wait_git(app, |app| {
        app.log_view()
            .and_then(|view| view.details.as_ref())
            .and_then(|details| details.files.as_ref())
            .is_some_and(|files| files.len() > file)
    });
    app.press_log(LogTarget::File(file));
    wait_git(app, |app| {
        app.editor
            .active()
            .and_then(|d| d.diff.as_ref())
            .is_some_and(|view| view.image.is_some())
    });
}

/// 日志里点开提交改动的图片文件：左右两栏分别是修改前和修改后的图片，按栏宽等比缩放绘制。
#[test]
fn log_image_file_opens_before_and_after_previews() {
    let Some((mut app, root)) = image_log_app("git-image-diff", false) else {
        return;
    };
    open_image_file(&mut app, 0);

    let view = app
        .editor
        .active()
        .and_then(|d| d.diff.as_ref())
        .expect("图片差异标签");
    let image = view.image.as_ref().expect("图片差异");
    assert!(!image.same);
    let old = image.old.picture.as_ref().expect("修改前的图片");
    let new = image.new.picture.as_ref().expect("修改后的图片");
    assert_eq!((old.width, old.height), (4, 3));
    assert_eq!((new.width, new.height), (6, 5));
    let old_size = (old.width, old.height);
    assert!(image.old.error.is_none() && image.new.error.is_none());
    assert!(view.hunks.is_empty());
    assert!(!view.is_identical());

    // 绘制：两栏都按栏大小生成了位图；标题栏没有文字布局、折叠和改动导航按钮。
    paint(&mut app);
    let view = app
        .editor
        .active()
        .and_then(|d| d.diff.as_ref())
        .expect("图片差异标签");
    let image = view.image.as_ref().expect("图片差异");
    assert!(image.cache[0].is_some(), "左侧应绘制图片");
    assert!(image.cache[1].is_some(), "右侧应绘制图片");
    for (_, target) in &app.hits.diff {
        assert!(
            !matches!(
                target,
                DiffTarget::Layout | DiffTarget::Collapse | DiffTarget::Next | DiffTarget::Previous
            ),
            "图片差异不应有文字差异的按钮：{target:?}"
        );
    }
    assert!(
        app.hits
            .diff
            .iter()
            .any(|(_, target)| *target == DiffTarget::OpenFile),
        "图片差异应保留打开文件按钮"
    );

    // 两侧用同一个缩放倍数，保留两张图的相对大小。
    let left = image.cache[0].as_ref().unwrap().size;
    let right = image.cache[1].as_ref().unwrap().size;
    let (left_ratio, right_ratio) = (left.0 as f32 / 4.0, right.0 as f32 / 6.0);
    assert!(
        (left_ratio - right_ratio).abs() <= 1.0,
        "两侧缩放倍数应相同：{left:?} {right:?}"
    );

    // 点击左侧图片切换为原始大小：按原图尺寸生成位图。
    let hit = (app.hits.diff.iter())
        .find(|(_, target)| *target == DiffTarget::Image(0))
        .expect("左侧图片应可点击")
        .0;
    click(&mut app, (hit.x + hit.w / 2.0, hit.y + hit.h / 2.0));
    paint(&mut app);
    let view = app
        .editor
        .active()
        .and_then(|d| d.diff.as_ref())
        .expect("图片差异标签");
    let image = view.image.as_ref().expect("图片差异");
    assert!(!image.fit);
    assert_eq!(
        image.cache[0].as_ref().unwrap().size,
        (old_size.0 * 2, old_size.1 * 2),
        "原始大小按图片像素尺寸绘制"
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// 工作区改动的图片：单文件预览和「未提交的更改」标签里都显示图片差异，点图片可切换显示方式。
#[test]
fn worktree_and_combined_views_show_image_diffs() {
    let dir = search_folder("git-image-diff-worktree");
    git_in(&dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("icon.png"), png(4, 3, [255, 0, 0, 255])).unwrap();
    commit_icon(&dir, "add icon");
    std::fs::write(dir.join("icon.png"), png(6, 5, [0, 0, 255, 255])).unwrap();

    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    if git_unusable(&app) {
        return;
    }
    let root = app.editor.root().unwrap().to_path_buf();
    app.git_refresh();
    wait_git(&mut app, |app| {
        app.git
            .status
            .as_ref()
            .is_some_and(|s| s.entries.iter().any(|e| e.path.ends_with("icon.png")))
    });

    // 单文件预览：左侧是 HEAD 中的图片，右侧是工作区中的图片。
    app.config.git_combined_diff = Some(false);
    app.git_preview_changes(&root.join("icon.png"));
    wait_git(&mut app, |app| {
        app.editor
            .active()
            .and_then(|d| d.diff.as_ref())
            .is_some_and(|view| view.image.is_some())
    });
    let view = app
        .editor
        .active()
        .and_then(|d| d.diff.as_ref())
        .expect("工作区图片差异");
    let image = view.image.as_ref().expect("图片差异");
    assert_eq!(image.old.picture.as_ref().unwrap().width, 4);
    assert_eq!(image.new.picture.as_ref().unwrap().width, 6);
    assert_eq!(view.new.title, t!("git-diff-side-worktree"));
    paint(&mut app);
    assert!(
        app.hits
            .diff
            .iter()
            .any(|(_, target)| *target == DiffTarget::Image(0))
    );
    app.run_action(Action::CloseTab);

    // 「未提交的更改」：图片文件成为一段，段头显示尺寸变化，正文绘制图片。
    assert!(app.run_action(Action::GitShowAllChanges));
    wait_git(&mut app, |app| {
        app.combined_tab().is_some_and(|tab| {
            tab.sections.iter().any(|s| {
                s.path.ends_with("icon.png")
                    && matches!(&s.body, Body::Ready(view) if view.image.is_some())
            })
        })
    });
    paint(&mut app);
    let index = app
        .combined_tab()
        .unwrap()
        .sections
        .iter()
        .position(|s| s.path.ends_with("icon.png"))
        .unwrap();
    let hits = app
        .combined_tab()
        .unwrap()
        .section_hits
        .iter()
        .find(|(at, _)| *at == index)
        .expect("图片段应已绘制")
        .1
        .clone();
    let hit = hits
        .iter()
        .find(|(_, target)| *target == DiffTarget::Image(0))
        .expect("图片段中的图片应可点击")
        .0;
    click(&mut app, (hit.x + hit.w / 2.0, hit.y + hit.h / 2.0));
    paint(&mut app);
    let Body::Ready(view) = &app.combined_tab().unwrap().sections[index].body else {
        panic!("图片段应已准备好");
    };
    let image = view.image.as_ref().expect("图片差异");
    assert!(!image.fit, "点击图片应切换显示方式");
    assert!(image.cache[0].is_some() && image.cache[1].is_some());

    let _ = std::fs::remove_dir_all(&root);
}

/// 截图：提交里改动的图片文件，深浅两套配色（`image-diff-light`、`image-diff-dark`）。
#[test]
#[ignore]
fn shoot_image_diff() {
    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let Some((mut app, root)) = image_log_app(&format!("git-image-diff-shot-{theme}"), dark)
        else {
            return;
        };
        open_image_file(&mut app, 0);
        shoot(&mut app, &format!("image-diff-{theme}"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
