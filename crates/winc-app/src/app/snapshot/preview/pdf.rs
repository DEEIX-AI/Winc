//! PDF 预览的测试：翻页、缩放、查找和位置的记录。

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
use super::*;

/// PDF 打开后逐页显示：只渲染视口附近的页，缓存中只保留这几页；滚动到结尾后，前面的页从缓存中
/// 移除。文件损坏时显示原因，以及「重试」「用默认应用打开」两个按钮。
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn pdf_files_render_only_the_pages_in_view() {
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("pdf-pages");
    let path = dir.join("手册.pdf");
    std::fs::write(&path, sample_pdf(30)).unwrap();
    let mut app = open_pdf(&path, false);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.unsupported, Some(winc_editor::Unsupported::Pdf));
    assert!(doc.readonly);
    assert_eq!(app.preview.pdf.area, app.layout.editor);
    assert_eq!(
        app.preview
            .pdf
            .pages
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .len(),
        30
    );
    let first: Vec<usize> = app.preview.pdf.rendered.keys().copied().collect();
    assert!(first.contains(&0), "{first:?}");
    assert!(first.len() <= 4, "{first:?}");

    assert!(app.pdf_key(&Key::Named(NamedKey::End)));
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    assert_eq!(app.preview.pdf.scroll, app.preview.pdf.max_scroll());
    let last: Vec<usize> = app.preview.pdf.rendered.keys().copied().collect();
    assert!(last.contains(&29) && !last.contains(&0), "{last:?}");
    assert!(last.len() <= 4, "{last:?}");

    // 回归：页面滚出预览顶部时，超出预览区域的部分（包括边框）不绘制到标签栏上。
    let above = |app: &mut App| {
        paint(app);
        let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
        let scale = app.frame.renderer.as_ref().unwrap().scale();
        let rows = (app.preview.pdf.area.y * scale).floor() as usize;
        image.pixels[..rows * image.width as usize].to_vec()
    };
    app.preview.pdf.scroll = 0.0;
    let before = above(&mut app);
    app.preview.pdf.scroll = 300.0;
    assert_eq!(above(&mut app), before);

    let broken = dir.join("损坏.pdf");
    std::fs::write(&broken, b"not a pdf").unwrap();
    app.open_path(&broken);
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    assert_eq!(
        app.preview
            .pdf
            .pages
            .as_ref()
            .unwrap()
            .as_ref()
            .err()
            .map(String::as_str),
        Some(winc_i18n::t!("preview-pdf-invalid"))
    );
    assert_eq!(app.hits.placeholder.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 停下滚动时先渲染跨过视口中线的页，视口外预取的页排在它之后。正文的页还没渲染好时，缩略图栏
/// 已有的缩略图先放大显示；没有缩略图时显示白色底。
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn pdf_pages_in_view_render_first_and_thumbnails_stand_in() {
    let dir = sample_folder("pdf-order");
    let path = dir.join("长文档.pdf");
    std::fs::write(&path, sample_pdf(30)).unwrap();
    let mut app = open_pdf(&path, false);

    app.preview.pdf.scroll = app.preview.pdf.place_y(15, 0.0).unwrap();
    paint(&mut app);
    let order = app.pdf_render_order();
    let current = app.preview.pdf.page.unwrap().0;
    assert_eq!(
        order.first().map(|&(page, _)| page),
        Some(current),
        "{order:?}"
    );
    let above = order.iter().position(|&(page, _)| page == current - 1);
    assert!(above.is_some_and(|at| at > 0), "{order:?}");

    // 样本的每页有一个红色方块：正文中（缩略图栏右侧）出现红色，说明这一页画出了内容。
    app.preview.pdf.scroll = 0.0;
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    assert!(app.preview.pdf.thumbs.contains_key(&0));
    let red_in_body = |app: &App| {
        let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
        let (area, strip) = (app.preview.pdf.area, app.preview.pdf.strip);
        let px = |v: f32| (v * SCALE) as usize;
        let width = image.width as usize;
        (px(area.y)..px(area.bottom())).any(|y| {
            (px(strip.right()) + 1..px(area.right())).any(|x| {
                let c = image.pixels[y * width + x];
                let (r, g, b) = ((c >> 16) & 0xff, (c >> 8) & 0xff, c & 0xff);
                r > 200 && g < 80 && b < 80
            })
        })
    };
    assert!(red_in_body(&app));
    // 测试中绘制不收取渲染线程的结果：清空正文的位图后，这一帧只能用缩略图占位。
    app.preview.pdf.rendered.clear();
    paint(&mut app);
    assert!(red_in_body(&app));
    app.preview.pdf.rendered.clear();
    app.preview.pdf.thumbs.clear();
    paint(&mut app);
    assert!(!red_in_body(&app));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 预览中的 PDF 可以被其他程序改写，例如 LaTeX、Typst 重新编译：预览不占用文件，改写后按新的
/// 内容重新打开。回归：Windows 上按路径打开时系统映射着整个文件，改写失败（#609）。
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn a_previewed_pdf_can_be_rewritten_by_other_programs() {
    let dir = sample_folder("pdf-rewrite");
    let path = dir.join("论文.pdf");
    std::fs::write(&path, sample_pdf(3)).unwrap();
    let mut app = open_pdf(&path, false);
    let count = |app: &App| {
        let pages = app.preview.pdf.pages.as_ref().unwrap();
        pages.as_ref().unwrap().len()
    };
    assert_eq!(count(&app), 3);

    // 渲染线程仍持有文档时改写文件。
    std::fs::write(&path, sample_pdf(5)).unwrap();
    app.check_disk();
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    assert_eq!(count(&app), 5);
    let _ = std::fs::remove_dir_all(&dir);
}

/// PDF 预览左侧有缩略图栏：只渲染栏内附近的页，点击缩略图跳到该页，栏随当前页滚动，有自己的
/// 滚动条；右下角工具栏上的开关显示或隐藏它，并记入状态。
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn the_pdf_preview_lists_page_thumbnails() {
    use crate::app::preview::pdf::PdfTool;

    let dir = sample_folder("pdf-thumbnails");
    let path = dir.join("长文档.pdf");
    std::fs::write(&path, sample_pdf(30)).unwrap();
    let mut app = open_pdf(&path, false);
    let (area, strip) = (app.preview.pdf.area, app.preview.pdf.strip);
    assert!(strip.w > 0.0 && strip.h == area.h && strip.x == area.x);
    // 只渲染栏内及其上下各一项的缩略图，不是全部 30 页；正文的页不受影响。
    let listed = app.preview.pdf.thumbs.len();
    assert!((3..30).contains(&listed), "{listed}");
    assert!(app.preview.pdf.thumbs.contains_key(&0) && app.preview.pdf.rendered.contains_key(&0));

    // 点击第 3 页的缩略图：正文滚动到该页，栏内该页成为当前页。
    let (third, to) = app.hits.pdf_thumbs[2];
    assert!(to > 0.0);
    click(&mut app, (third.x + third.w / 2.0, third.y + third.h / 2.0));
    assert_eq!(app.preview.pdf.scroll, to);
    paint(&mut app);
    assert_eq!(app.preview.pdf.current, 2);

    // 在栏上滚动只滚动栏，正文不动；在正文上滚动到结尾后，栏跟到最后一页。
    app.on_mouse_move(strip.x + strip.w / 2.0, strip.y + strip.h / 2.0);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -400.0,
    )));
    assert!(app.preview.pdf.strip_scroll > 0.0);
    assert_eq!(app.preview.pdf.scroll, to);
    app.scroll_pdf(-f32::MAX);
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    assert_eq!(app.preview.pdf.current, 29);
    assert!(app.preview.pdf.thumbs.contains_key(&29) && !app.preview.pdf.thumbs.contains_key(&0));
    assert!(
        app.hits
            .pdf_thumbs
            .iter()
            .any(|(rect, _)| rect.bottom() >= strip.bottom() - 40.0)
    );

    // 栏内有滚动条：按住滑块拖到底，栏滚到最后；正文不动。
    let scroll = app.preview.pdf.scroll;
    let strip = app.preview.pdf.strip;
    let (at, content) = (app.preview.pdf.strip_scroll, app.preview.pdf.strip_height);
    let thumb = crate::layout::scrollbar_thumb(strip, at, content).unwrap();
    app.on_mouse_move(strip.right() - 3.0, thumb.y + thumb.h / 2.0);
    assert!(matches!(
        app.pointer.hover,
        Hover::Scrollbar(crate::layout::Scrollbar::PdfStrip)
    ));
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(strip.right() - 3.0, strip.y - 50.0);
    assert_eq!(app.preview.pdf.strip_scroll, 0.0);
    app.on_mouse_move(strip.right() - 3.0, strip.bottom() + 50.0);
    assert_eq!(app.preview.pdf.strip_scroll, content - strip.h);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.preview.pdf.scroll, scroll);

    // 点击工具栏上的开关：隐藏缩略图栏，正文占满预览区域，缩略图释放；再点一次恢复。
    let tool = |app: &App, tool: PdfTool| {
        let (rect, _) = *app.hits.pdf_tools.iter().find(|(_, t)| *t == tool).unwrap();
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    let press = |app: &mut App, which: PdfTool| {
        let at = tool(app, which);
        click(app, at);
    };
    let toggle = tool(&app, PdfTool::Thumbnails);
    app.on_mouse_move(toggle.0, toggle.1);
    assert_eq!(app.pointer.hover, Hover::PdfTool(PdfTool::Thumbnails));
    click(&mut app, toggle);
    assert!(app.state.pdf_thumbnails_hidden);
    paint(&mut app);
    assert_eq!(app.preview.pdf.strip.w, 0.0);
    assert!(app.preview.pdf.thumbs.is_empty() && app.hits.pdf_thumbs.is_empty());
    press(&mut app, PdfTool::Thumbnails);
    paint(&mut app);
    assert!(!app.state.pdf_thumbnails_hidden && app.preview.pdf.strip.w > 0.0);

    // 工具栏上的缩放按钮：放大、缩小各一档，点击倍数还原。
    press(&mut app, PdfTool::ZoomIn);
    assert_eq!(app.preview.pdf.zoom, 1.25);
    paint(&mut app);
    press(&mut app, PdfTool::ZoomOut);
    press(&mut app, PdfTool::ZoomOut);
    assert_eq!(app.preview.pdf.zoom, 0.8);
    paint(&mut app);
    press(&mut app, PdfTool::ZoomReset);
    assert_eq!(app.preview.pdf.zoom, 1.0);

    // 只有一页的文档没有缩略图栏，工具栏上也没有它的开关。
    let single = dir.join("单页.pdf");
    std::fs::write(&single, sample_pdf(1)).unwrap();
    app.open_path(&single);
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    assert_eq!(app.preview.pdf.strip.w, 0.0);
    assert!(
        app.hits
            .pdf_tools
            .iter()
            .all(|(_, t)| *t != PdfTool::Thumbnails)
    );
    assert_eq!(app.hits.pdf_tools.len(), 3);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归（#105）：某一页渲染失败时在页面中央显示原因，不再空白；失败的页不在每一帧重新请求。
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn a_page_that_fails_to_render_shows_why_instead_of_staying_blank() {
    let dir = sample_folder("pdf-failure");
    let path = dir.join("sample.pdf");
    std::fs::write(&path, sample_pdf(2)).unwrap();
    let mut app = open_pdf(&path, false);
    let width = app.preview.pdf.rendered[&0].width;
    let height = app.preview.pdf.rendered[&0].height;

    // 第一页渲染失败：记下原因，不再请求。
    app.preview.pdf.rendered.remove(&0);
    app.fail_pdf_page(0, width, "无法渲染此页（错误代码 0x80004005）");
    assert!(app.preview.pdf.failed.contains_key(&(0, width)));
    paint(&mut app);
    assert!(!app.preview.pdf.is_busy(), "失败的页被重新请求");
    assert!(!app.preview.pdf.rendered.contains_key(&0));

    // 页面可见部分不再全是白色：在中央画出了失败的原因（页面比视口高时画在可见部分的中央）。
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let scale = app.frame.renderer.as_ref().unwrap().scale();
    let area = app.preview.pdf.area;
    let top = ((area.y + 32.0) * scale) as usize + 2;
    let bottom = ((area.bottom() * scale) as usize).min(top + height as usize) - 2;
    let left = ((area.x + area.w / 2.0) * scale) as usize - width as usize / 2 + 2;
    let row = image.width as usize;
    let white = image.pixels[top * row + left];
    let drawn = (top..bottom)
        .any(|y| (left..left + width as usize - 4).any(|x| image.pixels[y * row + x] != white));
    assert!(drawn, "失败的页仍然是空白");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 第 1 页上有三条书签（一章和它的两节，各在页内不同高度），第 9 页一条（页从 0 起）。
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
const BOOKMARKS: [(&str, usize, usize, u32); 4] = [
    ("Introduction", 0, 1, 792),
    ("Background", 1, 1, 500),
    ("Method", 1, 1, 200),
    ("Results", 0, 9, 792),
];

/// 大纲列出 PDF 的书签：层级与目录相同；点击一条滚到它指向的位置（同一页上的几条各到各处），
/// 读到的书签高亮；行尾写出页码。没有书签的 PDF 给出说明。
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn the_outline_lists_pdf_bookmarks_and_turns_to_their_pages() {
    use crate::app::{OutlineEmpty, OutlineTarget};
    use crate::keymap::Action;

    let dir = sample_folder("pdf-outline");
    let path = dir.join("论文.pdf");
    std::fs::write(&path, outlined_pdf(12, &BOOKMARKS)).unwrap();
    let mut app = open_pdf(&path, false);
    app.run_action(Action::ShowOutline);
    paint(&mut app);
    let outline = &app.panels.outline;
    assert!(matches!(outline.kind, crate::app::OutlineKind::Pages(_)));
    assert_eq!(outline.empty, None);
    let tree: Vec<(&str, usize, usize)> = (outline.items.iter())
        .map(|s| (s.name.as_str(), s.depth, s.line))
        .collect();
    let want: Vec<(&str, usize, usize)> = BOOKMARKS.iter().map(|b| (b.0, b.1, b.2)).collect();
    assert_eq!(tree, want);
    // 第 0 页在第一条书签之前：没有高亮。
    assert_eq!(app.outline_current(&app.outline_rows()), None);

    let row = |app: &App, i| {
        let (rect, _) = *(app.hits.outline.iter())
            .find(|(_, t)| *t == OutlineTarget::Row(i))
            .unwrap();
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    let mut last = -1.0;
    for i in 0..3 {
        let at = row(&app, i);
        click(&mut app, at);
        paint(&mut app);
        let scroll = app.preview.pdf.scroll;
        assert!(scroll > last, "第 {i} 条：{scroll} 应在 {last} 之下");
        last = scroll;
        assert_eq!(app.outline_current(&app.outline_rows()), Some(i));
    }
    assert_eq!(app.focus, crate::app::Focus::Editor);
    // 往回点同一页上靠前的一条，也滚回去。
    let at = row(&app, 0);
    click(&mut app, at);
    paint(&mut app);
    assert!(app.preview.pdf.scroll < last);
    assert_eq!(app.outline_current(&app.outline_rows()), Some(0));
    let at = row(&app, 3);
    click(&mut app, at);
    paint(&mut app);
    assert_eq!(app.preview.pdf.current, 9);
    assert_eq!(app.outline_current(&app.outline_rows()), Some(3));

    let plain = dir.join("plain.pdf");
    std::fs::write(&plain, sample_pdf(2)).unwrap();
    app.open_path(&plain);
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    paint(&mut app);
    assert_eq!(app.panels.outline.empty, Some(OutlineEmpty::NoBookmarks));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
#[ignore = "截图，手动运行"]
fn shoot_pdf() {
    for dark in [false, true] {
        let dir = sample_folder("pdf-shot");
        let path = dir.join("手册.pdf");
        std::fs::write(&path, sample_pdf(5)).unwrap();
        let mut app = open_pdf(&path, dark);
        let theme = if dark { "dark" } else { "light" };
        shoot(&mut app, &format!("pdf-{theme}"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
