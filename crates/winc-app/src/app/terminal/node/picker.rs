//! 命令「选择 Node 版本」：在快速打开的卡片里列出本机找到的 Node（见 [`super::found`]）和
//! 「自动选择」，键入文字筛选；输入 node 可执行文件的路径时列出这个路径。选中后记为打开的这组
//! 目录的 Node（[`App::choose_node`]），之后新建的终端、运行配置和插件命令都用它。
//!
//! 结果列表的各行是 [`NodeList::row`] 的下标：0 是「自动选择」，之后依次是找到的版本，有输入
//! 的路径时是输入的路径，末尾是「写入 .nvmrc」和「下载 Node.js 版本…」；进入下载模式后列出
//! 可以下载的版本。

use std::path::{Path, PathBuf};

use winc_i18n::t;

use super::download::Release;
use super::found::{self, NodeInstall, NodeSource};
use super::nvmrc;
use super::resolve::NodeResolution;
use super::{source_label, warning_text};
use crate::app::input::palette::{matched, needle, rate};
use crate::app::lifecycle::notice::NoticeKind;
use crate::app::workspace::picker::{home_dir, typed_path};
use crate::app::{App, Focus};

/// 面板中列出的 Node 版本。
#[derive(Debug)]
pub(crate) struct NodeList {
    /// 找到的版本，按 [`found::installations`] 的顺序。
    pub(crate) found: Vec<NodeInstall>,
    /// 输入框中写的 node 可执行文件（存在的文件）；没有写路径时为 `None`。
    pub(crate) typed: Option<NodeInstall>,
    /// 打开的各个目录，用来把路径写成相对路径。
    pub(crate) folders: Vec<PathBuf>,
    /// 「自动选择」当前解析到的版本与警告。
    pub(crate) resolution: NodeResolution,
    /// 「写入 .nvmrc」行的目标（本地根目录与解析到的版本）；版本未知或现有内容一致时为 `None`。
    pub(crate) nvmrc: Option<nvmrc::Target>,
    /// 是否处于下载模式（列出可以下载的 Node 版本）。
    pub(crate) download: bool,
    /// 下载模式里正在后台获取版本列表。
    pub(crate) loading: bool,
    /// 下载模式里可以下载的版本，最新在前。
    pub(crate) releases: Vec<Release>,
}

impl Default for NodeList {
    fn default() -> Self {
        Self {
            found: Vec::new(),
            typed: None,
            folders: Vec::new(),
            resolution: NodeResolution::none(),
            nvmrc: None,
            download: false,
            loading: false,
            releases: Vec::new(),
        }
    }
}

/// 列表中的一行。
#[derive(Debug, Clone, Copy)]
pub(crate) enum NodeRow<'a> {
    /// 按项目配置自动选择（见 [`super::resolve`]）。
    Auto,
    /// 一个 node 可执行文件。
    Interpreter(&'a NodeInstall),
    /// 把当前解析到的版本写入项目根目录的 `.nvmrc`。
    WriteNvmrc,
    /// 进入下载模式：列出可以下载的 Node 版本。
    Download,
    /// 下载列表中的一个版本。
    Release(&'a Release),
}

impl NodeList {
    /// 结果列表中的下标 `hit` 对应的行。
    pub(crate) fn row(&self, hit: usize) -> Option<NodeRow<'_>> {
        if self.download {
            return self.releases.get(hit).map(NodeRow::Release);
        }
        if hit == 0 {
            return Some(NodeRow::Auto);
        }
        if hit <= self.found.len() {
            return self.found.get(hit - 1).map(NodeRow::Interpreter);
        }
        if self.typed.is_some() && hit == self.found.len() + 1 {
            return self.typed.as_ref().map(NodeRow::Interpreter);
        }
        if self.write_hit() == Some(hit) {
            return Some(NodeRow::WriteNvmrc);
        }
        if self.download_hit() == Some(hit) {
            return Some(NodeRow::Download);
        }
        None
    }

    /// 「写入 .nvmrc」行在结果列表中的下标：排在找到的版本和输入的路径之后。
    fn write_hit(&self) -> Option<usize> {
        self.nvmrc
            .as_ref()
            .map(|_| self.found.len() + 1 + usize::from(self.typed.is_some()))
    }

    /// 「下载 Node.js 版本…」行在结果列表中的下标：排在找到的版本、输入的路径和「写入 .nvmrc」
    /// 之后。
    fn download_hit(&self) -> Option<usize> {
        Some(
            self.found.len()
                + 1
                + usize::from(self.typed.is_some())
                + usize::from(self.nvmrc.is_some()),
        )
    }

    /// 行的名字：「自动选择」、「写入 .nvmrc（版本）」、「下载 Node.js 版本…」、下载列表中的
    /// 版本，或版本号加上来源，例如 `Node 16.20.2 (nvm)`。
    pub(crate) fn title(&self, row: NodeRow<'_>) -> String {
        match row {
            NodeRow::Auto => t!("terminal-node-auto").to_owned(),
            NodeRow::WriteNvmrc => match &self.nvmrc {
                Some(target) => {
                    t!(
                        "terminal-node-write-nvmrc",
                        version = target.version.to_string()
                    )
                }
                None => String::new(),
            },
            NodeRow::Download => t!("terminal-node-download").to_owned(),
            NodeRow::Release(release) => {
                let mut title = t!(
                    "terminal-node-status",
                    version = release.version.to_string()
                );
                if release.lts.is_some() {
                    title.push_str(&format!(" ({})", t!("terminal-node-download-lts")));
                }
                title
            }
            NodeRow::Interpreter(install) => {
                let mut title = match install.version {
                    Some(version) => t!("terminal-node-status", version = version.to_string()),
                    None => t!("terminal-node-status-unknown").to_owned(),
                };
                // 手输的路径记为 PATH 来源但不在 PATH 中（`path_rank` 为 0），不标出来源。
                if install.source != NodeSource::Path || install.path_rank > 0 {
                    title.push_str(&format!(" ({})", source_label(install.source)));
                }
                title
            }
        }
    }

    /// 名字后面淡色写出的说明：node 可执行文件或 `.nvmrc` 的路径（项目中的写成相对路径）；
    /// 下载列表中的版本写 LTS 代号与发布日期；「自动选择」写出它怎样选、解析到哪个版本或有遇到
    /// 什么警告。
    pub(crate) fn detail(&self, row: NodeRow<'_>) -> String {
        match row {
            NodeRow::Auto => self.auto_detail(),
            NodeRow::Interpreter(install) => self.relative(&install.exe),
            NodeRow::WriteNvmrc => match &self.nvmrc {
                Some(target) => t!(
                    "terminal-node-write-nvmrc-detail",
                    path = self.relative(&target.root.join(".nvmrc"))
                ),
                None => String::new(),
            },
            NodeRow::Download => String::new(),
            NodeRow::Release(release) => release.detail(),
        }
    }

    /// 「自动选择」一行的说明：有警告时列出警告，否则列出解析到的版本，没有解析到时说明规则。
    fn auto_detail(&self) -> String {
        if !self.resolution.warnings.is_empty() {
            return self
                .resolution
                .warnings
                .iter()
                .map(warning_text)
                .collect::<Vec<_>>()
                .join(" ");
        }
        let Some(exe) = &self.resolution.exe else {
            return t!("terminal-node-auto-detail").to_owned();
        };
        let name = match self.resolution.version {
            Some(version) => version.to_string(),
            None => exe.display().to_string(),
        };
        t!("terminal-node-auto-resolved", name = name)
    }

    /// 「自动选择」一行有警告（绘制时用警告色）。
    pub(crate) fn auto_warns(&self) -> bool {
        !self.resolution.warnings.is_empty()
    }

    /// `path` 在打开的某个目录中时写成相对于它的路径，否则写成以 `~` 开头或完整的路径。
    fn relative(&self, path: &Path) -> String {
        let folder = self.folders.iter().find(|folder| path.starts_with(folder));
        winc_editor::display_path(path, folder.map(PathBuf::as_path))
    }
}

impl App {
    /// 命令「选择 Node 版本」：在面板中列出找到的版本和「自动选择」，停在当前的选择上。
    ///
    /// 要先打开本机的目录：远程主机和 WSL 发行版中的目录不支持选择本机的 Node。
    pub(in crate::app) fn open_node_picker(&mut self) {
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            self.flash(t!("workspace-open-folder-first"));
            return;
        };
        if winc_backend::is_remote(&root) || winc_editor::wsl::locate_here(&root).is_some() {
            self.flash(t!("terminal-node-unsupported"));
            return;
        }
        self.finish_name_input();
        let folders: Vec<PathBuf> = std::iter::once(root.clone())
            .chain(self.extra_folders())
            .collect();
        let chosen = self.chosen_node();
        let mut list = NodeList {
            found: self.node_installations(),
            folders,
            ..NodeList::default()
        };
        // 选择的 node 不在找到的里面（例如输入的路径）时也列出，停在它上面。
        if let Some(chosen) = &chosen {
            let windows = cfg!(windows);
            let key = found::path_key(chosen, windows);
            if !(list.found.iter()).any(|f| found::path_key(&f.exe, windows) == key) {
                let install = {
                    let mut probe = |path: &Path| self.node_probe(path);
                    found::describe(chosen, &mut probe)
                };
                list.found.insert(0, install);
            }
        }
        list.resolution = self.node_resolution();
        list.nvmrc = nvmrc::target(&root, list.resolution.version);
        let picker = &mut self.overlays.picker;
        picker.places = None;
        picker.branch_rows = None;
        picker.location_rows = None;
        picker.folders = false;
        picker.recent_files = false;
        picker.vim_list = None;
        picker.remote = None;
        picker.languages = false;
        picker.wsl_distros = false;
        picker.snippets = false;
        picker.notices = false;
        picker.python = None;
        picker.node = Some(list);
        picker.open = true;
        picker.doc = self.editor.active().map(|d| d.id);
        picker.input.set_text("");
        self.set_focus(Focus::Picker);
        self.picker_refresh();
        let at = self.overlays.picker.hits.iter().position(|&hit| {
            let list = self.overlays.picker.node.as_ref();
            match list.and_then(|list| list.row(hit)) {
                Some(NodeRow::Auto) => chosen.is_none(),
                Some(NodeRow::Interpreter(install)) => chosen.as_ref() == Some(&install.exe),
                Some(NodeRow::WriteNvmrc)
                | Some(NodeRow::Download)
                | Some(NodeRow::Release(_))
                | None => false,
            }
        });
        self.overlays.picker.selected = at.unwrap_or(0);
        self.relayout();
        self.picker_reveal();
        self.reset_blink();
        self.request_redraw();
    }

    /// 按查询筛选：正常列表中，没有查询时按顺序列出，末尾是「写入 .nvmrc」和「下载 Node.js
    /// 版本…」；输入的是存在的文件的路径时只列出它；否则按名字匹配，名字不匹配的再按路径匹配，
    /// 排在后面。下载模式中按版本号筛选可下载的版本。
    pub(in crate::app) fn node_picker_refresh(&mut self) {
        let query = self.overlays.picker.input.text().to_owned();
        let downloading = self
            .overlays
            .picker
            .node
            .as_ref()
            .is_some_and(|list| list.download);
        let typed = match downloading {
            true => None,
            false => typed_path(&query, home_dir().as_deref()).map(|path| {
                let mut probe = |exe: &Path| self.node_probe(exe);
                found::describe(&path, &mut probe)
            }),
        };
        let Some(list) = self.overlays.picker.node.as_mut() else {
            return;
        };
        list.typed = typed;
        let hits = if list.download {
            let needle = needle(&query);
            let mut ranked: Vec<((u8, u32), usize)> = (0..list.releases.len())
                .filter_map(|hit| {
                    let row = list.row(hit)?;
                    if needle.is_empty() {
                        return Some(((0, 0), hit));
                    }
                    let by_title = rate(&needle, &list.title(row)).map(|score| (0, score));
                    let by_detail = || rate(&needle, &list.detail(row)).map(|score| (1, score));
                    Some((by_title.or_else(by_detail)?, hit))
                })
                .collect();
            ranked.sort_by_key(|&(rank, hit)| (rank, hit));
            ranked.into_iter().map(|(_, hit)| hit).collect()
        } else if list.typed.is_some() {
            vec![list.found.len() + 1]
        } else {
            let count = list.found.len() + 1;
            let needle = needle(&query);
            let mut ranked: Vec<((u8, u32), usize)> = (0..count)
                .filter_map(|hit| {
                    let row = list.row(hit)?;
                    if needle.is_empty() {
                        return Some(((0, 0), hit));
                    }
                    let by_title = rate(&needle, &list.title(row)).map(|score| (0, score));
                    let by_path = || rate(&needle, &list.detail(row)).map(|score| (1, score));
                    Some((by_title.or_else(by_path)?, hit))
                })
                .collect();
            ranked.sort_by_key(|&(rank, hit)| (rank, hit));
            let mut hits: Vec<usize> = ranked.into_iter().map(|(_, hit)| hit).collect();
            if needle.is_empty() {
                if let Some(write) = list.write_hit() {
                    hits.push(write);
                }
                if let Some(download) = list.download_hit() {
                    hits.push(download);
                }
            }
            hits
        };
        self.overlays.picker.hits = hits;
    }

    /// 第 `row` 行（`Picker::hits` 中的下标）的名字中命中查询的字符下标，绘制时标出。
    pub(crate) fn node_matched(&self, row: usize) -> Vec<usize> {
        let picker = &self.overlays.picker;
        let needle = needle(picker.input.text());
        let Some(list) = picker.node.as_ref() else {
            return Vec::new();
        };
        (picker.hits.get(row))
            .and_then(|&hit| list.row(hit))
            .map_or_else(Vec::new, |row| matched(&needle, &list.title(row)))
    }

    /// 选用选中的 Node，在状态栏说明；选中「写入 .nvmrc」时写文件，选中「下载 Node.js 版本…」
    /// 时进入下载模式，选中要下载的版本时开始下载。
    pub(in crate::app) fn node_picker_accept(&mut self) {
        enum Choice {
            Auto,
            Interpreter(PathBuf),
            WriteNvmrc,
            Download,
            Release(Release),
        }
        let Some((choice, title)) = (|| {
            let picker = &self.overlays.picker;
            let list = picker.node.as_ref()?;
            let row = picker
                .hits
                .get(picker.selected)
                .and_then(|&hit| list.row(hit))?;
            let choice = match row {
                NodeRow::Auto => Choice::Auto,
                NodeRow::Interpreter(install) => Choice::Interpreter(install.exe.clone()),
                NodeRow::WriteNvmrc => Choice::WriteNvmrc,
                NodeRow::Download => Choice::Download,
                NodeRow::Release(release) => Choice::Release(release.clone()),
            };
            Some((choice, list.title(row)))
        })() else {
            return;
        };
        match choice {
            Choice::Auto => {
                self.close_picker();
                self.set_focus(Focus::Editor);
                self.choose_node(None);
                self.flash(t!("terminal-node-chosen", name = title));
            }
            Choice::Interpreter(exe) => {
                self.close_picker();
                self.set_focus(Focus::Editor);
                self.choose_node(Some(exe));
                self.flash(t!("terminal-node-chosen", name = title));
            }
            Choice::WriteNvmrc => {
                let Some(target) = self
                    .overlays
                    .picker
                    .node
                    .as_ref()
                    .and_then(|list| list.nvmrc.clone())
                else {
                    return;
                };
                let written = nvmrc::write(&target.root, target.version);
                self.close_picker();
                self.set_focus(Focus::Editor);
                match written {
                    Ok(()) => self.flash(t!(
                        "terminal-node-nvmrc-written",
                        version = target.version.to_string()
                    )),
                    Err(error) => self.notify(
                        NoticeKind::Error,
                        t!(
                            "terminal-node-nvmrc-write-failed",
                            error = error.to_string()
                        ),
                    ),
                }
            }
            Choice::Download => self.enter_node_download(),
            Choice::Release(release) => self.start_node_download(&release),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_node_path_sets_and_clears_the_session_choice() {
        let dir = tempfile::tempdir().expect("temp dir");
        let exe = dir
            .path()
            .join("v18.19.0")
            .join(if cfg!(windows) { "node.exe" } else { "node" });
        std::fs::create_dir_all(exe.parent().expect("parent")).expect("create dir");
        std::fs::write(&exe, b"").expect("write node");

        let mut app = App::for_test(Default::default(), Default::default());
        app.open_path(dir.path());
        app.open_node_picker();
        assert!(app.overlays.picker.open);
        assert!(app.overlays.picker.node.is_some());
        assert!(app.overlays.picker.python.is_none());

        // 输入 node 可执行文件的路径：只列出这一项，回车把它记为当前目录的选择。
        let typed = exe.to_string_lossy().into_owned();
        app.overlays.picker.input.set_text(&typed);
        app.picker_refresh();
        assert_eq!(app.overlays.picker.hits.len(), 1);
        let hit = app.overlays.picker.hits[0];
        let list = app.overlays.picker.node.as_ref().expect("node list");
        let Some(NodeRow::Interpreter(install)) = list.row(hit) else {
            panic!("输入的路径应列为一个解释器行");
        };
        assert_eq!(install.exe, exe);
        assert_eq!(
            install
                .version
                .map(|version| version.to_string())
                .as_deref(),
            Some("18.19.0")
        );
        app.node_picker_accept();
        assert!(!app.overlays.picker.open);
        assert!(app.overlays.picker.node.is_none());
        assert_eq!(app.chosen_node(), Some(exe.clone()));

        // 重新打开：停在当前选择上；选「自动选择」清掉选择。
        app.open_node_picker();
        let selected = app.overlays.picker.selected;
        let list = app.overlays.picker.node.as_ref().expect("node list");
        let hit = app.overlays.picker.hits[selected];
        assert!(matches!(
            list.row(hit),
            Some(NodeRow::Interpreter(install)) if install.exe == exe
        ));
        // 末尾的「写入 .nvmrc」行：确认后写出当前选择的版本。
        let write = app.overlays.picker.hits.iter().position(|&hit| {
            let list = app.overlays.picker.node.as_ref().expect("node list");
            matches!(list.row(hit), Some(NodeRow::WriteNvmrc))
        });
        app.overlays.picker.selected = write.expect("write .nvmrc row");
        app.node_picker_accept();
        assert!(!app.overlays.picker.open);
        assert_eq!(app.chosen_node(), Some(exe.clone()));
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".nvmrc")).expect("read .nvmrc"),
            "18.19.0\n"
        );

        // 内容已一致时不再列出「写入 .nvmrc」行；选「自动选择」清掉选择。
        app.open_node_picker();
        assert!(!app.overlays.picker.hits.iter().any(|&hit| {
            let list = app.overlays.picker.node.as_ref().expect("node list");
            matches!(list.row(hit), Some(NodeRow::WriteNvmrc))
        }));
        let auto = app.overlays.picker.hits.iter().position(|&hit| {
            let list = app.overlays.picker.node.as_ref().expect("node list");
            matches!(list.row(hit), Some(NodeRow::Auto))
        });
        app.overlays.picker.selected = auto.expect("auto row");
        app.node_picker_accept();
        assert_eq!(app.chosen_node(), None);
        assert!(!app.overlays.picker.open);
    }
}
