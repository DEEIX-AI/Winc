//! 文件树 [`Workspace`] 的测试：按变化只重读受影响的目录、改名与移动保持展开、复制不覆盖、
//! 选中跟随行变化、按需展开的缓存，以及连续单子目录的合并显示和递归展开。

use std::fs;

use super::*;

#[test]
fn rename_keeps_expansion_and_rejects_bad_names() {
    let root = crate::test_util::scratch("ws-rename");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();
    fs::write(root.join("readme.md"), "").unwrap();
    fs::write(root.join("other.md"), "").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    ws.set_compact(false);
    let root = ws.root.clone();
    ws.reveal(&root.join("src/deep/x.py"));

    // 目录改名：已展开的子目录仍然展开，并选中新名字所在的行。
    let lib = ws.rename(&root.join("src"), "lib").unwrap();
    assert_eq!(lib, root.join("lib"));
    assert!(root.join("lib/deep/x.py").is_file());
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["lib", "deep", "x.py", "other.md", "readme.md"]);
    assert_eq!(ws.selected_entry().unwrap().path, lib);

    // 只改大小写。
    let upper = ws.rename(&root.join("readme.md"), "README.md").unwrap();
    assert!(ws.rows().iter().any(|e| e.name == "README.md"));
    assert_eq!(upper, root.join("README.md"));

    // 重名、空名字、含斜杠、根目录本身都被拒绝，原文件保持不变。
    for bad in ["other.md", "", "  ", "a/b", "..", "."] {
        assert!(ws.rename(&upper, bad).is_err(), "{bad:?}");
    }
    assert!(ws.rename(&root, "x").is_err());
    assert!(upper.is_file());

    // 同名：什么都不做。
    assert_eq!(ws.rename(&upper, "README.md").unwrap(), upper);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn move_into_keeps_expansion_and_refuses_what_cannot_be_moved() {
    let root = crate::test_util::scratch("ws-move");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();
    fs::write(root.join("readme.md"), "a").unwrap();
    fs::write(root.join("lib/readme.md"), "b").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    ws.set_compact(false);
    let root = ws.root.clone();
    ws.reveal(&root.join("src/deep/x.py"));

    // 目录移入另一个目录：其中已展开的子目录仍然展开，树展开到新位置并选中它。
    let moved = ws.move_into(&root.join("src"), &root.join("lib")).unwrap();
    assert_eq!(moved, root.join("lib/src"));
    assert!(root.join("lib/src/deep/x.py").is_file());
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        ["lib", "src", "deep", "x.py", "readme.md", "readme.md"]
    );
    assert_eq!(ws.selected_entry().unwrap().path, moved);

    // 移回根目录。已在目标目录中时什么都不做。
    let back = ws.move_into(&moved, &root).unwrap();
    assert_eq!(back, root.join("src"));
    assert_eq!(ws.move_into(&back, &root).unwrap(), back);

    // 不能移入自身及其子目录，根目录本身不能移动，同名项不被覆盖。
    assert!(ws.move_into(&back, &back).is_err());
    assert!(ws.move_into(&back, &back.join("deep")).is_err());
    assert!(ws.move_into(&root, &back).is_err());
    let clash = ws.move_into(&root.join("readme.md"), &root.join("lib"));
    assert_eq!(clash.unwrap_err().to_string(), "「lib」中已有同名项");
    assert_eq!(fs::read_to_string(root.join("lib/readme.md")).unwrap(), "b");
    assert!(root.join("readme.md").is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn copy_into_copies_folders_and_never_overwrites() {
    let base = crate::test_util::scratch("ws-copy");
    let (root, outside) = (base.join("project"), base.join("outside"));
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::create_dir_all(outside.join("assets/icons")).unwrap();
    fs::write(root.join("lib/readme.md"), "old").unwrap();
    fs::write(outside.join("readme.md"), "new").unwrap();
    fs::write(outside.join("assets/icons/a.svg"), "<svg/>").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    let root = ws.root.clone();

    // 复制文件：原文件还在，树展开到副本并选中它。
    let copied = ws.copy_into(&outside.join("readme.md"), &root).unwrap();
    assert_eq!(copied, root.join("readme.md"));
    assert_eq!(fs::read_to_string(&copied).unwrap(), "new");
    assert!(outside.join("readme.md").is_file());
    assert_eq!(ws.selected_entry().unwrap().path, copied);

    // 同名项不被覆盖，副本依次改名。
    let second = ws
        .copy_into(&outside.join("readme.md"), &root.join("lib"))
        .unwrap();
    assert_eq!(second, root.join("lib/readme 2.md"));
    assert_eq!(
        fs::read_to_string(root.join("lib/readme.md")).unwrap(),
        "old"
    );
    let third = ws
        .copy_into(&outside.join("readme.md"), &root.join("lib"))
        .unwrap();
    assert_eq!(third, root.join("lib/readme 3.md"));

    // 复制目录：连同其中的内容；不能复制进自身内部，也不能复制到工作区外。
    let assets = ws
        .copy_into(&outside.join("assets"), &root.join("lib"))
        .unwrap();
    assert!(assets.join("icons/a.svg").is_file());
    let lib = root.join("lib");
    assert!(ws.copy_into(&lib, &lib.join("assets")).is_err());
    assert!(ws.copy_into(&root.join("readme.md"), &outside).is_err());

    let _ = fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn renaming_onto_a_different_file_that_differs_only_in_case_is_refused() {
    let root = crate::test_util::scratch("ws-case");
    fs::write(root.join("makefile"), "lower").unwrap();
    // 在不区分大小写的文件系统上，这里写入的是同一个文件，无法覆盖被测情形。
    if fs::write(root.join("Makefile"), "upper").is_ok()
        && fs::read_to_string(root.join("makefile")).unwrap() == "lower"
    {
        let mut ws = Workspace::open(&root).unwrap();
        let root = ws.root.clone();
        assert!(ws.rename(&root.join("makefile"), "Makefile").is_err());
        assert_eq!(fs::read_to_string(root.join("Makefile")).unwrap(), "upper");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_case_only_rename_does_not_replace_another_entry() {
    let root = crate::test_util::scratch("ws-case-other");
    let (from, other) = (root.join("a"), root.join("b"));
    fs::write(&from, "from").unwrap();
    fs::write(&other, "other").unwrap();
    assert!(rename_case(&from, other.clone(), false).is_err());
    assert_eq!(fs::read_to_string(&from).unwrap(), "from");
    assert_eq!(fs::read_to_string(&other).unwrap(), "other");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn lazy_expand_cache_and_reveal() {
    let root = crate::test_util::scratch("ws");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join("README.md"), "").unwrap();
    fs::write(root.join("src/main.py"), "").unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();

    let mut ws = Workspace::open(&root).unwrap();
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["src", "README.md"]);

    ws.toggle(0);
    let names: Vec<_> = ws
        .rows()
        .iter()
        .map(|e| (e.name.as_str(), e.depth))
        .collect();
    assert_eq!(
        names,
        vec![("src", 0), ("deep", 1), ("main.py", 1), ("README.md", 0)]
    );

    // 缓存生效：磁盘上新增的文件在 `refresh` 之前看不到。
    fs::write(root.join("src/new.py"), "").unwrap();
    ws.toggle(0);
    ws.toggle(0);
    assert_eq!(ws.rows().len(), 4);
    ws.refresh();
    assert_eq!(ws.rows().len(), 5);

    let target = winc_config::files::canonicalize(root.join("src/deep/x.py")).unwrap();
    ws.reveal(&target);
    assert_eq!(
        ws.selected.map(|i| ws.rows()[i].name.as_str()),
        Some("x.py")
    );
    // 每一行记着上级和子孙的范围，应与按缩进推算的结果一致。
    let rows = ws.rows();
    for (i, e) in rows.iter().enumerate() {
        let parent = rows[..i].iter().rposition(|p| p.depth < e.depth);
        assert_eq!(e.parent, parent.filter(|_| e.depth > 0), "{}", e.name);
        let end = i
            + 1
            + rows[i + 1..]
                .iter()
                .take_while(|c| c.depth > e.depth)
                .count();
        assert_eq!(e.end, end, "{}", e.name);
    }

    // 新建：选中文件时建在它旁边，可以带多级目录，已存在时不覆盖。
    let dir = ws.target_dir();
    assert_eq!(dir, ws.root.join("src/deep"));
    let made = ws.create(&dir, "a/b.py", EntryKind::File).unwrap();
    assert_eq!(made, ws.root.join("src/deep/a/b.py"));
    assert_eq!(ws.selected_entry().map(|e| e.name.as_str()), Some("b.py"));
    assert!(ws.create(&dir, "a/b.py", EntryKind::File).is_err());
    assert!(ws.create(&dir, "../x", EntryKind::Dir).is_err());
    ws.create(&ws.root.clone(), "docs", EntryKind::Dir).unwrap();
    assert!(ws.root.join("docs").is_dir());

    // 全部折叠后选中最外层的目录。
    ws.reveal(&made);
    ws.collapse_all();
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["docs", "src", "README.md"]);
    assert_eq!(ws.selected_entry().map(|e| e.name.as_str()), Some("src"));

    // 多目录工作区中，全部折叠同时收起所有顶层目录行。
    let extra = crate::test_util::scratch("ws-tree-extra");
    fs::create_dir_all(extra.join("sub")).unwrap();
    fs::write(extra.join("sub/file.rs"), "").unwrap();
    ws.add_folder(&extra).unwrap();
    ws.reveal(&extra.join("sub/file.rs"));
    assert!(ws.rows().len() > 2);
    ws.collapse_all();
    assert_eq!(ws.rows().len(), 2);
    assert!(ws.rows().iter().all(|e| !e.expanded));
    fs::remove_dir_all(&extra).unwrap();

    fs::remove_dir_all(&root).unwrap();
}

/// 返回各行显示的名字和缩进层级。
#[cfg(unix)]
fn labels(ws: &Workspace) -> Vec<(String, usize)> {
    ws.rows()
        .iter()
        .map(|e| (e.label().into_owned(), e.depth))
        .collect()
}

#[cfg(unix)]
#[test]
fn a_symlink_cycle_does_not_expand_forever() {
    let root = crate::test_util::scratch("ws-compact-link");
    fs::create_dir_all(root.join("a")).unwrap();
    std::os::unix::fs::symlink(root.join("a"), root.join("a/again")).unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    ws.toggle(0);
    assert_eq!(labels(&ws), [("a".to_owned(), 0), ("again".to_owned(), 1)]);
}

#[test]
fn listing_quick_keeps_show_excluded() {
    let mut listing = Listing {
        show_excluded: true,
        ..Listing::default()
    };
    // 不需要元数据时原样返回。
    assert_eq!(listing.quick(), listing);
    // 需要元数据时退回只按名称排列，但保留「显示已排除项」开关。
    listing.details = true;
    let quick = listing.quick();
    assert!(quick.show_excluded);
    assert!(!quick.metadata());
}

#[test]
fn show_excluded_lists_excluded_entries_except_default_names() {
    let root = crate::test_util::scratch("ws-excluded");
    fs::create_dir_all(root.join("dist")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join("dist/b.js"), "").unwrap();
    fs::write(root.join(".git/config"), "").unwrap();
    fs::write(root.join(".DS_Store"), "").unwrap();
    fs::write(root.join("a.rs"), "").unwrap();
    fs::write(root.join("keep.rs"), "").unwrap();

    let names = |ws: &Workspace| -> Vec<String> {
        let mut list: Vec<String> = ws.rows().iter().map(|e| e.name.clone()).collect();
        list.sort();
        list
    };
    let mut ws = Workspace::open(&root).unwrap();

    // 自定义规则同样排除 `.git`、`.DS_Store` 时：默认只列未排除项；打开开关后只多出普通排除项，
    // `DEFAULT_EXCLUDE` 里的名字即使被当前规则排除也保持隐藏。
    winc_search::set_exclude(
        &root,
        Some(&[
            "/dist/".into(),
            "/a.rs".into(),
            ".git".into(),
            ".DS_Store".into(),
        ]),
    );
    assert!(!ws.set_show_excluded(false));
    ws.refresh();
    assert!(!ws.show_excluded());
    assert_eq!(names(&ws), ["keep.rs"]);

    assert!(ws.set_show_excluded(true));
    ws.refresh();
    assert_eq!(names(&ws), ["a.rs", "dist", "keep.rs"]);

    // 重复设置相同的值不用重读。
    assert!(!ws.set_show_excluded(true));

    // 关闭开关并重读：又只剩未被排除的条目。
    assert!(ws.set_show_excluded(false));
    ws.refresh();
    assert_eq!(names(&ws), ["keep.rs"]);

    // 自定义 `files.exclude` 会替换默认名单：规则本身不排除 `.git`、`.DS_Store` 时，
    // 开关也不改变它们的可见性。
    winc_search::set_exclude(&root, Some(&["/dist/".into(), "/a.rs".into()]));
    assert!(ws.set_show_excluded(true));
    ws.refresh();
    assert_eq!(names(&ws), [".DS_Store", ".git", "a.rs", "dist", "keep.rs"]);

    // 默认规则只排除 `DEFAULT_EXCLUDE` 名单：两种模式下 `dist` 都不被规则排除，
    // `.git`、`.DS_Store` 都保持隐藏。
    winc_search::set_exclude(&root, None);
    assert!(ws.set_show_excluded(false));
    ws.refresh();
    assert_eq!(names(&ws), ["a.rs", "dist", "keep.rs"]);
    assert!(ws.set_show_excluded(true));
    ws.refresh();
    assert_eq!(names(&ws), ["a.rs", "dist", "keep.rs"]);

    winc_search::set_exclude(&root, None);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn stale_scan_with_old_show_excluded_is_not_adopted() {
    let root = crate::test_util::scratch("ws-stale-excluded");
    fs::create_dir_all(root.join("dist")).unwrap();
    fs::write(root.join("dist/b.js"), "").unwrap();
    fs::write(root.join("keep.rs"), "").unwrap();
    winc_search::set_exclude(&root, Some(&["/dist/".into()]));

    let names =
        |ws: &Workspace| -> Vec<String> { ws.rows().iter().map(|e| e.name.clone()).collect() };
    let mut ws = Workspace::open(&root).unwrap();
    assert_eq!(names(&ws), ["keep.rs"]);

    // 打开开关前发出的扫描按旧规则读出；换入时开关已打开，旧结果不换入，改为按新开关重读。
    let stale = ws.scan(None).run();
    assert!(ws.set_show_excluded(true));
    ws.apply_scan(stale);
    assert_eq!(names(&ws), ["keep.rs"]);
    let rescan = ws.take_missing().expect("按旧开关读出的目录要重新读取");
    ws.apply_scan(rescan.run());
    assert_eq!(names(&ws), ["dist", "keep.rs"]);

    winc_search::set_exclude(&root, None);
    let _ = fs::remove_dir_all(&root);
}
