//! Window creation and inheritance of the active workspace context.

use super::*;

impl Winc {
    /// 新建一个窗口；带 `folder` 时在里面打开它。
    ///
    /// 目录已经开在某个窗口里时切到那个窗口；关着的窗口（macOS 上关掉了最后一个窗口）先拿来用。
    /// 当前窗口处于全屏时，新窗口同样进入全屏。`cascade` 为真时新窗口相对当前窗口往右下错开，
    /// 否则用目录记下的大小和位置。`token` 同 [`Self::open_targets`]。
    pub(super) fn new_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        folder: Option<PathBuf>,
        token: Option<String>,
        cascade: bool,
    ) -> Option<WindowKey> {
        #[cfg(target_os = "macos")]
        let tab_parent = if crate::macos::window_tabs_enabled() {
            self.recent_editor_key(true).and_then(|key| {
                let slot = self.windows.iter().find(|s| s.key == key)?;
                (slot.tab_selected && !slot.app.is_fullscreen()).then_some((key, slot.tab_group))
            })
        } else {
            None
        };
        #[cfg(target_os = "macos")]
        let existing: Vec<_> = self
            .windows
            .iter()
            .filter(|s| !s.app.window.hidden)
            .map(|s| s.key)
            .collect();
        let key = self.new_window_with_fullscreen(event_loop, folder, token, cascade, true)?;
        #[cfg(target_os = "macos")]
        if let Some((parent, group)) = tab_parent
            && !existing.contains(&key)
            && key != parent
            && self.by_key(key).is_some_and(|app| !app.is_fullscreen())
        {
            if let Some(slot) = self.windows.iter_mut().find(|s| s.key == key) {
                slot.tab_group = group;
            }
            self.select_window_tab(key);
        }
        Some(key)
    }

    pub(super) fn new_window_with_fullscreen(
        &mut self,
        event_loop: &ActiveEventLoop,
        folder: Option<PathBuf>,
        token: Option<String>,
        cascade: bool,
        inherit_fullscreen: bool,
    ) -> Option<WindowKey> {
        let folder = folder.map(|f| winc_editor::given_path(&f));
        if let Some(key) = folder
            .as_ref()
            .and_then(|f| self.shared.window_with(f, None))
        {
            if let Some(app) = self.by_key(key) {
                app.set_activation(token);
                app.raise();
            }
            return Some(key);
        }
        let Some(template) = self.template.clone() else {
            if let Some(app) = self.active_key().and_then(|key| self.by_key(key)) {
                app.flash(winc_i18n::t!("cmd-one-off-no-new-window"));
            }
            return None;
        };
        let ai_context = self.recent_editor_key(true).and_then(|key| {
            self.windows
                .iter()
                .find(|slot| slot.key == key)
                .map(|slot| slot.app.winc_ai_context())
        });
        // 当前窗口处于全屏时，新窗口同样进入全屏。
        let fullscreen = inherit_fullscreen
            && (self.windows.iter())
                .find(|slot| Some(slot.key) == self.active_key())
                .is_some_and(|slot| slot.app.is_fullscreen());
        // 关着的窗口在开始页上，拿来用，不再建一个。
        let hidden = self
            .windows
            .iter()
            .find(|s| s.app.window.hidden && !s.app.is_settings_window())
            .map(|s| s.key);
        if let Some(key) = hidden {
            #[cfg(target_os = "macos")]
            {
                let group = self.new_tab_group();
                if let Some(slot) = self.windows.iter_mut().find(|slot| slot.key == key) {
                    slot.tab_group = group;
                    slot.tab_selected = true;
                }
            }
            if let Some(app) = self.by_key(key) {
                if ai_context.is_some() {
                    app.skip_setup_for_new_window();
                }
                match &folder {
                    Some(folder) => app.open_folder_now(folder),
                    None => app.show_startup_view(),
                }
                app.set_activation(token);
                app.raise();
                if fullscreen {
                    app.enter_fullscreen();
                }
                if let Some(context) = ai_context {
                    app.inherit_winc_ai(context);
                }
            }
            self.activate(key);
            self.refresh_shared();
            return Some(key);
        }

        // 配置用当前窗口的（和配置文件一样，各窗口之间已同步），最近列表重新读。
        let from = self.active_key().and_then(|key| {
            let slot = self.windows.iter().find(|s| s.key == key)?;
            let app = &slot.app;
            let from = app.cascade_from().filter(|_| cascade);
            Some((app.config.clone(), from, Some(app.fonts())))
        });
        let (config, cascade, fonts) = from.unwrap_or_default();
        // 同一进程中新开的窗口复用来源窗口的字体和字形缓存，两者配置相同，无需重新加载。
        let fonts = match fonts.map_or_else(|| crate::app::new_font_system(&font_set(&config)), Ok)
        {
            Ok(fonts) => fonts,
            Err(e) => {
                eprintln!("winc: 无法初始化渲染：{e}");
                return None;
            }
        };
        let mut editor = Editor::default();
        editor.tab_width = config.tab_width.unwrap_or(editor.tab_width);
        editor.set_indent_defaults(config.insert_spaces, config.tab_width);
        let (key, proxy) = self.reserve();
        let mut app = App::new(editor, proxy, Bench::off(), config, fonts, template.themes);
        if ai_context.is_some() {
            app.skip_setup_for_new_window();
        }
        app.watch_git_output();
        app.store.config_path = template.config_path;
        // 新窗口从文件读状态：先等其他窗口提交的修改写完。
        winc_config::state_writer::flush();
        app.state = (template.state_path.as_deref())
            .map(State::load_from)
            .unwrap_or_default();
        app.vim_restore_history();
        app.git.commit.set_flat(!app.git_commit_tree_on());
        let sort = crate::app::CommitSort::from_key(&app.state.commit_sort);
        app.git.commit.set_sort(sort);
        app.restore_panel_width();
        app.editor.diff_unified = app.config.diff_inline == Some(true);
        (app.editor).set_align_columns(app.config.align_columns != Some(false));
        (app.editor).set_render_controls(app.render_control_characters());
        app.editor.diff_collapse = app.config.diff_collapse_unchanged != Some(false);
        app.editor.diff_indent_heuristic = app.config.diff_indent_heuristic != Some(false);
        app.apply_preview_state();
        app.store.state_path = template.state_path;
        app.backup.root = template.backup_root;
        app.opening.cascade = cascade;
        app.opening.fullscreen = fullscreen;
        self.add(key, app);
        self.activate(key);
        let app = self.by_key(key)?;
        match &folder {
            Some(folder) => app.open_folder_now(folder),
            None => app.show_startup_view(),
        }
        app.set_activation(token);
        app.resumed(event_loop);
        if let Some(context) = ai_context {
            app.inherit_winc_ai(context);
        }
        self.refresh_shared();
        Some(key)
    }
}
