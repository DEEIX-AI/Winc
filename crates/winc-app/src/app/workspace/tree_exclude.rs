//! 文件树的排除交互：右键「从项目排除」「取消排除」「编辑排除规则」与「⋯」里的「显示已排除项」。
//!
//! 规则写入各目录所属工作区根的 `.winc/config.json` 的 `files.exclude`，由 `winc-config` 保留注释
//! 原地编辑。显示开关只在本次会话内生效，开启时被排除项以淡色显示，搜索与快速打开照旧过滤。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use winc_config::{Config, exclude_pattern, files_exclude_span, project_config_path};
use winc_core::Lines;
use winc_editor::EntryKind;
use winc_i18n::t;

use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::{App, NoticeKind};

/// 单个右键候选目标的排除状态摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct ExcludeCandidate {
    /// 所属工作区根；不在工作区内或本身就是工作区根时为 `None`（不可排除）。
    pub root: Option<PathBuf>,
    /// 是否被当前生效规则排除（含祖先目录连带排除）。
    pub excluded: bool,
    /// 锚定规则在项目 `files.exclude` 中精确存在（可直接精确删除，无需动通配规则）。
    pub removable: bool,
}

impl ExcludeCandidate {
    /// 是否允许右键排除它。
    fn excludable(&self) -> bool {
        self.root.is_some() && !self.excluded
    }
}

/// 菜单插入的位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    Top,
    BeforeRename,
    BeforeDelete,
}

/// 计算一组目标的菜单分类摘要，规则同时供菜单显示和执行使用，保证看到的项数与执行一致。
pub(in crate::app) fn exclude_candidates(
    paths: &[PathBuf],
    root_of: &impl Fn(&Path) -> Option<PathBuf>,
    excluded_of: &impl Fn(&Path, bool) -> bool,
    is_dir_of: &impl Fn(&Path) -> bool,
    project_rules_of: &impl Fn(&Path) -> Vec<String>,
) -> Vec<ExcludeCandidate> {
    paths
        .iter()
        .map(|path| {
            let root = root_of(path).filter(|folder| folder != path);
            let Some(folder) = &root else {
                return ExcludeCandidate {
                    root: None,
                    excluded: false,
                    removable: false,
                };
            };
            let is_dir = is_dir_of(path);
            let excluded = excluded_of(path, is_dir);
            let removable = exclude_pattern(folder, path, is_dir)
                .is_some_and(|pattern| project_rules_of(folder).contains(&pattern));
            ExcludeCandidate {
                root: root.clone(),
                excluded,
                removable,
            }
        })
        .collect()
}

/// 由候选状态生成要插入的菜单命令与插入位置。
fn exclude_menu_plan(candidates: &[ExcludeCandidate]) -> (Vec<MenuCommand>, Placement) {
    use MenuCommand::{TreeEditExclude, TreeExclude, TreeUnexclude};
    let filtered: Vec<ExcludeCandidate> = candidates
        .iter()
        .filter(|c| c.root.is_some())
        .cloned()
        .collect();
    let candidates = filtered.as_slice();
    if candidates.is_empty() {
        return (Vec::new(), Placement::BeforeRename);
    }
    if candidates.len() == 1 {
        let candidate = &candidates[0];
        if !candidate.excluded {
            return (vec![TreeExclude(1)], Placement::BeforeRename);
        }
        if candidate.removable {
            return (vec![TreeUnexclude(1)], Placement::Top);
        }
        return (vec![TreeEditExclude], Placement::Top);
    }
    let exclude_count = candidates.iter().filter(|c| c.excludable()).count();
    let unexclude_count = candidates
        .iter()
        .filter(|c| c.excluded && c.removable)
        .count();
    let mut commands = Vec::new();
    if exclude_count > 0 {
        commands.push(TreeExclude(exclude_count));
    }
    if unexclude_count > 0 {
        commands.push(TreeUnexclude(unexclude_count));
    }
    (commands, Placement::BeforeDelete)
}

/// 把排除菜单项插入现有菜单 `menu` 并清理多余分隔线。
pub(in crate::app) fn insert_tree_exclude(
    mut menu: Vec<MenuEntry>,
    candidates: &[ExcludeCandidate],
) -> Vec<MenuEntry> {
    use MenuEntry::{Item, Separator};
    let (commands, placement) = exclude_menu_plan(candidates);
    if commands.is_empty() {
        return menu;
    }
    let items: Vec<MenuEntry> = commands.into_iter().map(|c| Item(c, true)).collect();
    match placement {
        Placement::Top => {
            let mut all = items;
            all.push(Separator);
            all.extend(menu);
            return tidy_separators(all);
        }
        Placement::BeforeRename => {
            let at = position_of_command(&menu, MenuCommand::Rename).unwrap_or(menu.len());
            insert_group(&mut menu, at, items);
        }
        Placement::BeforeDelete => {
            let at = position_of_command(&menu, MenuCommand::Delete).unwrap_or(menu.len());
            insert_group(&mut menu, at, items);
        }
    }
    tidy_separators(menu)
}

fn position_of_command(menu: &[MenuEntry], command: MenuCommand) -> Option<usize> {
    menu.iter()
        .position(|entry| matches!(entry, MenuEntry::Item(c, _) if *c == command))
}

/// 在 `at` 前插入一组菜单项和一条分隔线（`at` 前紧邻的分隔线被替换，不产生相邻分隔线）。
fn insert_group(menu: &mut Vec<MenuEntry>, at: usize, items: Vec<MenuEntry>) {
    use MenuEntry::Separator;
    let start = if at > 0 && matches!(menu[at - 1], Separator) {
        at - 1
    } else {
        at
    };
    menu.splice(start..at, items.into_iter().chain([Separator]));
}

/// 去掉首尾分隔线并合并相邻分隔线。
fn tidy_separators(menu: Vec<MenuEntry>) -> Vec<MenuEntry> {
    use MenuEntry::Separator;
    let mut kept: Vec<MenuEntry> = Vec::with_capacity(menu.len());
    for entry in menu {
        if matches!(entry, Separator) && matches!(kept.last(), None | Some(Separator)) {
            continue;
        }
        kept.push(entry);
    }
    if matches!(kept.last(), Some(Separator)) {
        kept.pop();
    }
    kept
}

/// 当前生效规则是否排除 `path`（检查自身与各级祖先目录）。
pub(in crate::app) fn excluded_by_rules(path: &Path, is_dir: bool) -> bool {
    let (root, rules) = winc_editor::rules_for(path);
    rules.excludes_path(&root, path, is_dir)
}

impl App {
    /// 切换文件树「显示已排除项」开关（会话级，不写入配置），开启后排除项淡色显示。
    pub(in crate::app) fn toggle_tree_show_excluded(&mut self) {
        let changed = match &mut self.editor.workspace {
            Some(ws) => {
                let next = !ws.show_excluded();
                ws.set_show_excluded(next)
            }
            None => false,
        };
        if changed {
            self.rescan_tree(|_| {});
            self.panels.tree.motion = None;
            self.clamp_tree_scroll();
        }
        self.request_redraw();
    }

    /// 绘制文件树行名时是否用淡色标出（「显示已排除项」开着且该项被生效规则排除）。
    pub(crate) fn tree_entry_excluded(&self, path: &Path, is_dir: bool) -> bool {
        self.editor
            .workspace
            .as_ref()
            .is_some_and(|ws| ws.show_excluded())
            && excluded_by_rules(path, is_dir)
    }

    /// 生成文件树右键菜单（`paths` 与执行时同一份选中集合）里要插入的排除菜单。
    pub(in crate::app) fn tree_exclude_inserted(
        &self,
        menu: Vec<MenuEntry>,
        paths: &[PathBuf],
    ) -> Vec<MenuEntry> {
        if self.editor.workspace.is_none() || paths.is_empty() {
            return menu;
        }
        let candidates = self.tree_exclude_candidates(paths);
        insert_tree_exclude(menu, &candidates)
    }

    /// 计算文件树菜单作用的目标集合：多选且右键点中其中一项时为选中根集合，否则为点中的那一项。
    pub(in crate::app) fn tree_exclude_targets(&self, clicked: Option<&Path>) -> Vec<PathBuf> {
        let Some(ws) = self.editor.workspace.as_ref() else {
            return Vec::new();
        };
        if let Some(clicked) = clicked {
            if ws.multi_selected() {
                self.tree_targets()
            } else {
                vec![clicked.to_path_buf()]
            }
        } else {
            Vec::new()
        }
    }

    fn tree_exclude_candidates(&self, paths: &[PathBuf]) -> Vec<ExcludeCandidate> {
        let Some(ws) = self.editor.workspace.as_ref() else {
            return Vec::new();
        };
        let is_dir_of = |path: &Path| -> bool { self.tree_item_is_dir(path) };
        let mut rules_by_root: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
        for path in paths {
            if let Some(folder) = ws.folder_of(path) {
                rules_by_root
                    .entry(folder.to_path_buf())
                    .or_insert_with(|| self.project_exclude_rules(folder));
            }
        }
        exclude_candidates(
            paths,
            &|p| ws.folder_of(p).map(Path::to_path_buf),
            &|p, dir| excluded_by_rules(p, dir),
            &is_dir_of,
            &|root| rules_by_root.get(root).cloned().unwrap_or_default(),
        )
    }

    /// 项目根 `root` 的 `.winc/config.json` 里的 `files.exclude`（远端读后台已取回的配置）。
    fn project_exclude_rules(&self, root: &Path) -> Vec<String> {
        if winc_backend::is_remote(root) {
            return self
                .remote_project(root)
                .and_then(|config| config.files_exclude.clone())
                .unwrap_or_default();
        }
        Config::load_project(root)
            .and_then(|(config, _)| config)
            .and_then(|config| config.files_exclude)
            .unwrap_or_default()
    }

    /// 批量从项目排除（`removing == false`）或取消精确排除（`removing == true`）。
    pub(in crate::app) fn apply_tree_exclude(&mut self, paths: &[PathBuf], removing: bool) {
        let candidates = self.tree_exclude_candidates(paths);
        let mut adds: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        let mut removes: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        for (path, candidate) in paths.iter().zip(&candidates) {
            let Some(root) = &candidate.root else {
                continue;
            };
            let is_dir = self.tree_item_is_dir(path);
            let Some(pattern) = exclude_pattern(root, path, is_dir) else {
                continue;
            };
            if removing {
                if candidate.excluded && candidate.removable {
                    removes.entry(root.clone()).or_default().insert(pattern);
                }
            } else if !candidate.excluded {
                adds.entry(root.clone()).or_default().insert(pattern);
            }
        }
        let mut batches = Vec::new();
        for root in adds
            .keys()
            .chain(removes.keys())
            .cloned()
            .collect::<BTreeSet<_>>()
        {
            let add: Vec<String> = adds.remove(&root).unwrap_or_default().into_iter().collect();
            let remove: Vec<String> = removes
                .remove(&root)
                .unwrap_or_default()
                .into_iter()
                .collect();
            if !add.is_empty() || !remove.is_empty() {
                batches.push((root, add, remove));
            }
        }
        if batches.is_empty() {
            return;
        }
        if !self.save_open_exclude_configs(&batches) {
            self.notify(NoticeKind::Warning, t!("workspace-exclude-save-aborted"));
            return;
        }
        for (root, add, remove) in batches {
            let cfg_path = project_config_path(&root);
            self.file_work_in_background(
                Some(vec![cfg_path.clone()]),
                move || winc_config::write_project_files_exclude(&root, &add, &remove),
                move |app, outcome| match outcome {
                    Ok(wrote) => {
                        if wrote {
                            app.project_config_changed(&cfg_path);
                            app.sync_documents(|p| p == cfg_path);
                        }
                        app.request_redraw();
                    }
                    Err(error) => {
                        app.notify(
                            NoticeKind::Error,
                            t!("workspace-exclude-write-failed", error = error.to_string()),
                        );
                        app.request_redraw();
                    }
                },
            );
        }
    }

    /// 打开要改的 `.winc/config.json` 若有未保存修改先同步保存；任一保存失败返回 `false`。
    fn save_open_exclude_configs(
        &mut self,
        batches: &[(PathBuf, Vec<String>, Vec<String>)],
    ) -> bool {
        let paths: Vec<PathBuf> = batches
            .iter()
            .map(|(root, _, _)| project_config_path(root))
            .collect();
        let ids: Vec<_> = self
            .editor
            .documents
            .iter()
            .filter(|doc| doc.is_dirty() && doc.path.as_ref().is_some_and(|p| paths.contains(p)))
            .map(|doc| doc.id)
            .collect();
        for id in ids {
            if !self.write_document(id, None, true) {
                return false;
            }
        }
        true
    }

    fn tree_item_is_dir(&self, path: &Path) -> bool {
        self.editor
            .workspace
            .as_ref()
            .and_then(|ws| ws.row_of(path).map(|i| ws.rows()[i].kind == EntryKind::Dir))
            .unwrap_or(false)
    }

    /// 打开排除规则所在的配置文件并定位到 `files.exclude`：优先项目配置；项目无排除规则而当前
    /// 项被用户全局规则排除时打开用户配置。
    pub(in crate::app) fn edit_tree_exclude_rule(&mut self, path: &Path) {
        let root = self
            .editor
            .workspace
            .as_ref()
            .and_then(|ws| ws.folder_of(path).map(Path::to_path_buf));
        let project_rules = root
            .as_ref()
            .map(|root| self.project_exclude_rules(root))
            .unwrap_or_default();
        // 项目无排除规则时，能被点到的排除项只能来自用户全局规则（内置默认项不会显示）。
        let use_user = project_rules.is_empty() && self.store.config_path.is_some();
        let target = if use_user {
            self.store.config_path.clone()
        } else {
            root.map(|root| project_config_path(&root))
        };
        let Some(target) = target else {
            return;
        };
        self.open_path_then(&target, move |app| {
            let Some(doc) = app.editor.active() else {
                return;
            };
            let text = doc.text().substring(0, doc.text().end_pos());
            if let Some(span) = files_exclude_span(&text, None) {
                let start = text[..span.start].chars().count();
                let len = text[span].chars().count().max(1);
                let (line, col) = doc.text().pos_to_line_col(start);
                app.go_to(line, col, len);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MenuCommand::{Delete, Rename, TreeEditExclude, TreeExclude, TreeUnexclude};
    use MenuEntry::{Item, Separator};

    fn candidate(
        root: Option<&str>,
        path: &str,
        is_dir: bool,
        excluded: bool,
        rules: &[&str],
    ) -> ExcludeCandidate {
        let root = root.map(PathBuf::from);
        let path = PathBuf::from(path);
        let removable = root.as_ref().is_some_and(|folder| {
            exclude_pattern(folder, &path, is_dir).is_some_and(|p| rules.contains(&p.as_str()))
        });
        let excludable_root = root
            .as_ref()
            .is_some_and(|folder| folder.as_path() != path.as_path());
        ExcludeCandidate {
            root: if excludable_root { root } else { None },
            excluded,
            removable,
        }
    }

    fn menu() -> Vec<MenuEntry> {
        vec![
            Item(MenuCommand::NewFile, true),
            Separator,
            Item(MenuCommand::CopyPath, true),
            Separator,
            Item(Rename, true),
            Item(Delete, true),
        ]
    }

    fn commands(menu: &[MenuEntry]) -> Vec<MenuCommand> {
        menu.iter()
            .filter_map(|e| match e {
                MenuEntry::Item(c, _) => Some(*c),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn exclude_candidate_summary_marks_removable_only_for_exact_project_rules() {
        let rules = vec!["*.log".to_string(), "/src/gen/".to_string()];
        let cands = exclude_candidates(
            &[
                PathBuf::from("/work/src/gen"),
                PathBuf::from("/work/debug.log"),
                PathBuf::from("/work"),
            ],
            &|_| Some(PathBuf::from("/work")),
            &|p, _| p.extension().is_some_and(|ext| ext == "log") || p.ends_with("gen"),
            &|p| p.ends_with("gen"),
            &|_| rules.clone(),
        );
        assert!(
            cands[0].excluded && cands[0].removable,
            "锚定规则应可精确删除"
        );
        assert!(
            cands[1].excluded && !cands[1].removable,
            "通配规则不可自动删"
        );
        assert_eq!(cands[2].root, None, "项目根本身不可排除");
    }

    #[test]
    fn single_exclude_inserts_before_rename_group() {
        let cands = vec![candidate(Some("/work"), "/work/a.rs", false, false, &[])];
        let updated = insert_tree_exclude(menu(), &cands);
        assert_eq!(
            commands(&updated),
            vec![
                MenuCommand::NewFile,
                MenuCommand::CopyPath,
                TreeExclude(1),
                Rename,
                Delete,
            ]
        );
        assert!(matches!(updated.last(), Some(Item(Delete, true))));
    }

    #[test]
    fn single_exact_excluded_is_topmost_with_unexclude() {
        let cands = vec![candidate(
            Some("/work"),
            "/work/dist",
            true,
            true,
            &["/dist/"],
        )];
        let updated = insert_tree_exclude(menu(), &cands);
        assert_eq!(
            commands(&updated),
            vec![
                TreeUnexclude(1),
                MenuCommand::NewFile,
                MenuCommand::CopyPath,
                Rename,
                Delete,
            ]
        );
        assert!(matches!(updated.get(1), Some(Separator)));
    }

    #[test]
    fn single_glob_excluded_offers_edit_rules_at_top() {
        let cands = vec![candidate(
            Some("/work"),
            "/work/debug.log",
            false,
            true,
            &["*.log"],
        )];
        let updated = insert_tree_exclude(menu(), &cands);
        assert_eq!(updated.first(), Some(&Item(TreeEditExclude, true)));
        assert!(matches!(updated.get(1), Some(Separator)));
    }

    #[test]
    fn multi_selection_counts_exclude_and_exact_unexclude_separately() {
        let cands = vec![
            candidate(Some("/work"), "/work/a.rs", false, false, &[]),
            candidate(Some("/work"), "/work/b.rs", false, false, &[]),
            candidate(Some("/work"), "/work/dist", true, true, &["/dist/"]),
            candidate(Some("/work"), "/work/x.log", false, true, &["*.log"]),
            candidate(Some("/work"), "/work", true, false, &[]),
        ];
        let m = vec![Item(MenuCommand::Cut, true), Separator, Item(Delete, true)];
        let updated = insert_tree_exclude(m, &cands);
        assert_eq!(
            commands(&updated),
            vec![MenuCommand::Cut, TreeExclude(2), TreeUnexclude(1), Delete]
        );
        assert!(matches!(updated.get(3), Some(Separator)));
    }

    #[test]
    fn root_only_or_empty_targets_add_nothing() {
        let cands = vec![candidate(Some("/work"), "/work", true, false, &[])];
        assert_eq!(insert_tree_exclude(menu(), &cands), menu());
        assert_eq!(insert_tree_exclude(menu(), &[]), menu());
    }
}
