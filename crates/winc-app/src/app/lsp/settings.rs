//! 设置的语言服务器页：按语言列出所用的服务器，在后台检查命令能否运行，以及选择、填写和加减语言。
//!
//! 各行沿用格式化页的 [`FormatRow`] 与绘制。检查与启动服务器使用同一次解析
//! （[`Shell::check_lsp`](winc_editor::shell::Shell::check_lsp)），页面显示的服务器即为启动时
//! 使用的服务器。

use std::collections::HashSet;

use winc_editor::shell::{LspCheck, VersionCheck};
use winc_lsp::{SERVERS, Server};
use winc_syntax::Language;

use crate::app::Focus;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuLabel, add_language_menu};
use crate::app::settings::FormatRow;
use crate::layout::{Setting, SettingsPage};

use super::*;

/// 一条服务器命令：（语言 ID，配置的命令）；未配置命令时为 `None`。
type CheckKey = (&'static str, Option<String>);

/// 检查结果必然相同的命令归为一类：未配置命令时按语言的内置候选（名称依次排列），配置了命令时
/// 按候选与命令本身；候选不同时配置的同一命令也可能对应不同的内置服务器。
type Same = (Vec<&'static str>, Option<String>);

/// 返回 `key` 所属的一类，见 [`Same`]。
fn same_check(key: &CheckKey) -> Same {
    let servers = winc_lsp::servers_for(key.0)
        .map(|server| server.name)
        .collect();
    (servers, key.1.clone())
}

/// 后台送回的一条检查结果：发出检查时的轮次（见 [`ServerChecks::round`]）、命令和结果。
#[derive(Debug)]
pub struct Checked(u64, CheckKey, LspCheck);

/// 语言服务器页各行的检查结果：在后台线程上得出，界面线程只读取，尚未得出的显示为正在查找。
///
/// 打开设置时清空；显示该页或搜索设置时开始检查，设置打开期间只补查新出现的命令。
#[derive(Debug, Default)]
pub(crate) struct ServerChecks {
    /// 当前的轮次：每次清空时加 1，此前发出的检查送回的结果作废。
    round: u64,
    /// 本次打开设置后是否已开始检查。
    started: bool,
    /// 已得出的结果。
    done: HashMap<CheckKey, LspCheck>,
    /// 已交给后台、尚未送回的命令。
    pending: HashSet<CheckKey>,
}

impl ServerChecks {
    /// 返回语言 `id` 使用命令 `configured` 时的检查结果；尚未得出时返回 `None`。
    fn get(&self, id: &'static str, configured: Option<&String>) -> Option<&LspCheck> {
        self.done.get(&(id, configured.cloned()))
    }
}

impl App {
    /// 打开设置时调用：丢弃上次的检查结果，只列出配置了命令的语言，检查在显示该页时开始。
    pub(in crate::app) fn reset_lsp_settings(&mut self) {
        let checks = &mut self.lsp.checks;
        checks.round += 1;
        checks.started = false;
        checks.done.clear();
        checks.pending.clear();
        self.refresh_lsp_rows();
    }

    /// 界面语言改变后重新生成各行。找不到程序或查询版本失败的结果带有按旧语言写出的原因，
    /// 丢弃后重新检查；其余结果不含界面文字，保留。
    pub(in crate::app) fn relocalize_lsp_rows(&mut self) {
        let checks = &mut self.lsp.checks;
        checks.round += 1;
        checks.pending.clear();
        checks.done.retain(|_, check| {
            check.program.is_ok() && !matches!(check.version, VersionCheck::Failed(_))
        });
        self.refresh_lsp_rows();
    }

    /// 每帧绘制前调用：显示语言服务器页或搜索设置时，开始本次打开设置后的检查。
    pub(in crate::app) fn track_lsp_settings(&mut self) {
        let shown = self.settings.selected.page() == SettingsPage::LanguageServices
            || self.settings_searching();
        if self.settings.open && self.lsp_enabled() && shown && !self.lsp.checks.started {
            self.lsp.checks.started = true;
            self.refresh_lsp_rows();
        }
    }

    /// 重新计算语言服务器页的列表和各行；检查已开始时把缺少的命令交给后台。
    ///
    /// 列出配置了命令的语言、内置服务器已找到的语言，以及已经列出的语言（含在设置中加入的），
    /// 按语言表的顺序排列。不访问磁盘。
    pub(in crate::app) fn refresh_lsp_rows(&mut self) {
        let checks = &self.lsp.checks;
        let commands = &self.config.lsp_commands;
        let found: Vec<&'static str> = (winc_syntax::languages().iter())
            .filter(|l| {
                commands.contains_key(l.id)
                    || checks.get(l.id, None).is_some_and(|c| c.program.is_ok())
            })
            .map(|l| l.id)
            .collect();
        let listed = &mut self.settings.listed.lsp;
        for id in found {
            if !listed.contains(&id) {
                listed.push(id);
            }
        }
        listed.sort_by_key(|id| winc_syntax::languages().iter().position(|l| l.id == *id));

        let rows: Vec<_> = (self.settings.listed.lsp.iter())
            .map(|&id| (Setting::LspCommand(id), self.lsp_row(id)))
            .collect();
        let tools = &mut self.settings.tool_rows;
        tools.retain(|(setting, _)| !matches!(setting, Setting::LspCommand(_)));
        tools.extend(rows);
        if self.lsp.checks.started {
            self.check_lsp_servers();
        }
    }

    /// 把缺少的检查交给后台：有内置服务器的各语言不配置命令时的选择，以及列出的语言配置的命令。
    ///
    /// 检查要在 `PATH` 中查找并运行程序，不在界面线程上进行。结果逐条送回
    /// （[`App::lsp_checked`]），某个服务器查询版本较慢时不推迟其他行。
    fn check_lsp_servers(&mut self) {
        let builtin = (winc_syntax::languages().iter())
            .filter(|l| winc_lsp::servers_for(l.id).next().is_some())
            .map(|l| (l.id, None));
        let commands = &self.config.lsp_commands;
        let listed = (self.settings.listed.lsp.iter()).map(|&id| (id, commands.get(id).cloned()));
        let checks = &mut self.lsp.checks;
        let wanted: Vec<CheckKey> = builtin
            .chain(listed)
            .filter(|key| !checks.done.contains_key(key) && checks.pending.insert(key.clone()))
            .collect();
        if wanted.is_empty() {
            return;
        }
        let round = checks.round;
        let shell = self.format.formatter.shell().clone();
        // 共用同一组内置服务器的语言（例如 C 与 C++）解析结果相同，只检查一次：查询版本要启动进程。
        let mut known: HashMap<Same, LspCheck> = HashMap::new();
        let mut check = move |key: CheckKey| {
            let same = same_check(&key);
            let result = known
                .entry(same)
                .or_insert_with(|| shell.check_lsp(key.0, key.1.as_deref()))
                .clone();
            Background::Checked(Checked(round, key, result))
        };
        match self.link.proxy.clone() {
            Some(proxy) => winc_editor::background::spawn_blocking(move || {
                for key in wanted {
                    let event = UserEvent::LspTask(Box::new(check(key)));
                    if proxy.send_event(event).is_err() {
                        return;
                    }
                }
            }),
            // 测试中没有事件循环：在当前线程上检查。
            None => {
                for key in wanted {
                    self.lsp_task(check(key));
                }
            }
        }
    }

    /// 接收一条检查结果并重新计算各行；属于已作废的轮次的结果丢弃。
    pub(super) fn lsp_checked(&mut self, Checked(round, key, check): Checked) {
        let checks = &mut self.lsp.checks;
        if round != checks.round {
            return;
        }
        checks.pending.remove(&key);
        checks.done.insert(key, check);
        if self.settings.open {
            self.refresh_lsp_rows();
            self.settings.cache = None;
            self.request_redraw();
        }
    }

    /// 返回语言 `id` 不配置命令时使用的内置服务器：按顺序找到的第一个；尚未检查或都未安装时为
    /// 第一个候选，没有内置服务器时为 `None`。
    fn lsp_default_server(&self, id: &'static str) -> Option<&'static Server> {
        let found = self.lsp.checks.get(id, None).and_then(|check| check.server);
        found.or_else(|| winc_lsp::servers_for(id).next())
    }

    /// 返回语言 `id` 使用的内置服务器：配置的命令为某个内置服务器时为该服务器，其他命令为
    /// `None`；未配置时见 [`App::lsp_default_server`]。
    fn lsp_server_of(&self, id: &'static str) -> Option<&'static Server> {
        match self.config.lsp_commands.get(id) {
            Some(command) => winc_lsp::server_with_command(id, command),
            None => self.lsp_default_server(id),
        }
    }

    /// 计算语言 `id` 一行上显示的内容：按钮上是所用的服务器，名称下方是程序与版本，或配置的命令。
    fn lsp_row(&self, id: &'static str) -> FormatRow {
        let configured = self.config.lsp_commands.get(id);
        let server = self.lsp_server_of(id);
        let tool = match (configured, server) {
            (_, Some(server)) => server.name,
            (Some(_), None) => t!("format-tool-custom"),
            (None, None) => t!("format-tool-unset"),
        };
        let unset = configured.is_none() && server.is_none();
        let custom = configured.filter(|_| server.is_none());
        let (detail, warning) = match self.lsp.checks.get(id, configured) {
            _ if unset => (t!("settings-lsp-no-server").to_owned(), None),
            None => (t!("lsp-searching").to_owned(), None),
            Some(check) => check_detail(custom, check),
        };
        let found = (self.lsp.checks.get(id, None)).is_some_and(|check| check.program.is_ok());
        FormatRow {
            tool: tool.to_owned(),
            unset,
            detail,
            auto: None,
            project: None,
            warning,
            install: Vec::new(),
            removable: configured.is_none() && !found,
        }
    }

    /// 返回语言 `id` 的服务器菜单：内置服务器、「自定义命令…」，配置了命令时有「恢复默认」，
    /// 可以移除时最后一项是「移除」。
    pub(in crate::app) fn lsp_server_menu(&self, id: &'static str) -> Vec<MenuEntry> {
        let servers = (SERVERS.iter().enumerate())
            .filter(|(_, server)| server.languages.contains(&id))
            .map(|(i, _)| MenuEntry::Item(MenuCommand::LspServerChoice(i), true));
        let configured = self.config.lsp_commands.contains_key(id);
        let removable =
            (self.settings.tool_row(Setting::LspCommand(id))).is_some_and(|r| r.removable);
        // 两组之间用分隔线隔开：可选的内置服务器；自定义命令及恢复、移除这一行的操作。
        let actions: Vec<_> = [
            Some(MenuCommand::ToolCustom),
            configured.then_some(MenuCommand::LspDefault),
            removable.then_some(MenuCommand::ToolRemove),
        ]
        .into_iter()
        .flatten()
        .map(|command| MenuEntry::Item(command, true))
        .collect();
        let mut menu: Vec<MenuEntry> = servers.collect();
        if !menu.is_empty() {
            menu.push(MenuEntry::Separator);
        }
        menu.extend(actions);
        menu
    }

    /// 返回语言服务器页「添加语言…」的菜单：尚未列出的语言，有内置服务器的排在前面。
    pub(in crate::app) fn lsp_language_menu(&self) -> Vec<MenuEntry> {
        add_language_menu(&self.settings.listed.lsp, |id| {
            winc_lsp::servers_for(id).next().is_some()
        })
    }

    /// 是否给语言 `id` 的服务器菜单中的 `command` 打勾：所用的内置服务器，或自定义命令。
    pub(in crate::app) fn lsp_menu_checked(&self, id: &'static str, command: MenuCommand) -> bool {
        let server = self.lsp_server_of(id);
        match command {
            MenuCommand::LspServerChoice(i) => server.is_some() && SERVERS.get(i) == server,
            MenuCommand::ToolCustom => {
                server.is_none() && self.config.lsp_commands.contains_key(id)
            }
            _ => false,
        }
    }

    /// 返回服务器菜单中内置服务器 `i` 的文字：未安装的在名字后注明；带默认参数的，下方是选用后
    /// 写入的命令。
    pub(in crate::app) fn lsp_server_label(&self, i: usize) -> MenuLabel {
        let Some(server) = SERVERS.get(i) else {
            return MenuLabel::plain("");
        };
        let title = match self.format.formatter.has(server.name) {
            Some(false) => t!("menu-tool-not-installed", name = server.name),
            _ => server.name.to_owned(),
        };
        MenuLabel {
            title,
            subtitle: (!server.args.is_empty()).then(|| server.command_line()),
            tooltip: None,
        }
    }

    /// 处理语言 `id` 的服务器菜单中选中的 `command`。
    ///
    /// 选中不配置时就会使用的服务器即删除配置，此后按内置顺序选取；选中其他内置服务器时写入它的
    /// 命令。「自定义命令…」进入输入框，「恢复默认」删除配置，「移除」把这种语言从列表中去掉。
    pub(in crate::app) fn settings_choose_lsp(&mut self, id: &'static str, command: MenuCommand) {
        let setting = Setting::LspCommand(id);
        self.settings.selected = setting;
        match command {
            MenuCommand::LspServerChoice(i) => {
                let Some(server) = SERVERS.get(i) else {
                    return;
                };
                let default = self.lsp_default_server(id) == Some(server);
                let command = (!default).then(|| server.command_line());
                self.settings_commit_lsp(id, command);
            }
            MenuCommand::ToolCustom => self.settings_start_editing(setting),
            MenuCommand::LspDefault => self.settings_commit_lsp(id, None),
            MenuCommand::ToolRemove => self.settings_remove_lsp_language(id),
            _ => {}
        }
    }

    /// 提交语言 `id` 的服务器命令并写回配置；`command` 为 `None`（清空）表示按内置顺序选取。
    ///
    /// 命令无法解析（例如以相对路径指定程序）时留在输入框中并说明原因，配置不变；找不到程序时
    /// 同样保存，提醒显示在名称下方。
    pub(in crate::app) fn settings_commit_lsp(
        &mut self,
        id: &'static str,
        command: Option<String>,
    ) {
        let setting = Setting::LspCommand(id);
        if let Some(Err(error)) = command
            .as_deref()
            .map(winc_editor::shell::validate_lsp_command)
        {
            self.settings.error = Some((setting, error));
            self.request_redraw();
            return;
        }
        self.settings.editing = None;
        self.settings.editing_original = None;
        self.settings.error = None;
        self.focus = Focus::Settings;
        let commands = &mut self.config.lsp_commands;
        let changed = match command {
            Some(command) => commands.insert(id.to_owned(), command.clone()) != Some(command),
            None => commands.remove(id).is_some(),
        };
        if changed {
            self.save_config();
        }
        self.refresh_lsp_rows();
        self.request_redraw();
    }

    /// 处理「添加语言…」菜单中选中的 `language`：加一行，并弹出这一行的服务器菜单；没有内置
    /// 服务器的语言只能填写命令，直接进入输入框。
    pub(in crate::app) fn settings_add_lsp_language(&mut self, language: &'static Language) {
        if !self.settings.listed.lsp.contains(&language.id) {
            self.settings.listed.lsp.push(language.id);
            self.refresh_lsp_rows();
        }
        let setting = Setting::LspCommand(language.id);
        self.settings.selected = setting;
        self.settings_scroll_into_view();
        if winc_lsp::servers_for(language.id).next().is_some() {
            self.settings_open_menu(setting);
        } else {
            self.settings_start_editing(setting);
        }
        self.request_redraw();
    }

    /// 把语言 `id` 从列表中移除（服务器菜单中的「移除」）。只有未配置命令、内置服务器也未找到
    /// 的语言可以移除。
    ///
    /// 选中项移到原位置上的下一行（已是最后一行时为上一行），没有语言了就选中「添加语言…」。
    fn settings_remove_lsp_language(&mut self, id: &'static str) {
        let setting = Setting::LspCommand(id);
        let listed = &mut self.settings.listed.lsp;
        let Some(index) = listed.iter().position(|&l| l == id) else {
            return;
        };
        listed.remove(index);
        self.settings.selected = (listed.get(index).or(listed.last()))
            .map_or(Setting::AddLspLanguage, |&next| Setting::LspCommand(next));
        if matches!(&self.settings.editing, Some((s, _)) if *s == setting) {
            self.settings_cancel_field();
        }
        if matches!(&self.settings.error, Some((s, _)) if *s == setting) {
            self.settings.error = None;
        }
        self.focus = Focus::Settings;
        self.refresh_lsp_rows();
        let max = self.settings_layout().max_scroll();
        self.settings.scroll = self.settings.scroll.min(max);
        self.request_redraw();
    }
}

/// 返回检查结果 `check` 在名称下方的说明和提醒。
///
/// 说明为自定义命令 `custom` 本身，或找到的程序及其版本；查询版本失败时附错误输出的第一行，
/// 提醒为「无法运行」。找不到程序时没有说明，提醒为原因。
fn check_detail(custom: Option<&String>, check: &LspCheck) -> (String, Option<String>) {
    let program = match &check.program {
        Ok(program) => program,
        Err(reason) => return (custom.cloned().unwrap_or_default(), Some(reason.clone())),
    };
    let shown = custom
        .cloned()
        .unwrap_or_else(|| winc_editor::display_path(program, None));
    let joined = |detail: &str| t!("lsp-server-detail", path = shown.as_str(), detail = detail);
    match &check.version {
        VersionCheck::Skipped | VersionCheck::Passed(None) => (shown, None),
        VersionCheck::Passed(Some(version)) => (joined(version), None),
        VersionCheck::Failed(reason) => (joined(reason), Some(t!("lsp-cannot-run").to_owned())),
    }
}
