//! 项目栏的显示、输入与工作区打开入口。

use std::path::Path;

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;
use winit::event::{MouseButton, MouseScrollDelta};

use crate::app::input::context_menu::{MenuCommand, MenuLabel, MenuTarget};
use crate::app::workspace::files::Pick;
use crate::app::{App, Hover, TextField};
use crate::cli::Target;
use crate::winc::Request;
use crate::winc::project_rail::Command;

pub(crate) const WIDTH: f32 = 116.0;
pub(crate) const ICON_ONLY_WIDTH: f32 = 64.0;
const ROW: f32 = 32.0;
const PAD: f32 = 6.0;

impl App {
    pub(in crate::app) fn project_action(&self, action: Command) {
        self.link.shared.request(Request::Project(action));
    }

    pub(in crate::app) fn request_project_open(&self, path: &Path) -> bool {
        if self.project_rail.is_none() {
            return false;
        }
        self.link
            .shared
            .request(Request::OpenProject(path.to_owned()));
        true
    }

    pub(in crate::app) fn rail_connected(&self, path: &Path, files: Vec<Target>) -> bool {
        let Some(key) = self.link.key.filter(|_| self.project_rail.is_some()) else {
            return false;
        };
        self.link
            .shared
            .request(Request::ProjectConnected(key, path.to_owned(), files));
        true
    }

    pub(crate) fn open_rail_target(&mut self, path: &Path) {
        if self.editor.root().is_some() {
            self.check_remote();
        } else if !self.project_connecting() && !self.reopen_remote(path) {
            self.open_folder_now(path);
        }
    }

    pub(crate) fn open_project_files(&mut self, files: &[Target]) {
        if !files.is_empty() {
            self.open_files(files);
        }
    }

    pub(in crate::app) fn jump_to_project(&mut self) {
        let rail = self.layout.project_rail;
        self.open_context_menu(MenuTarget::ProjectRailJump, (rail.x + PAD, rail.y + PAD));
    }

    pub(in crate::app) fn project_menu_label(&self, index: usize) -> MenuLabel {
        let Some(item) = self
            .project_rail
            .as_ref()
            .and_then(|rail| rail.items.get(index))
        else {
            return MenuLabel::plain("");
        };
        let path = winc_editor::display_path(&item.entry.path, None);
        let subtitle = match item.connected {
            Some(true) => Some(format!("{} · {path}", t!("project-rail-connected"))),
            Some(false) => Some(format!("{} · {path}", t!("project-rail-disconnected"))),
            None => Some(path),
        };
        MenuLabel {
            title: self.rail_entry_name(&item.entry),
            subtitle,
            tooltip: None,
        }
    }

    pub(in crate::app) fn project_rail_recent_label(&self, index: usize) -> MenuLabel {
        let Some(path) = self.state.recent.get(index) else {
            return MenuLabel::plain("");
        };
        MenuLabel {
            title: self.recent_title(path),
            subtitle: Some(winc_editor::display_path(path, None)),
            tooltip: None,
        }
    }

    fn rail_entry_name(&self, entry: &winc_config::ProjectEntry) -> String {
        entry
            .name
            .clone()
            .or_else(|| self.state.recent_alias(&entry.path).map(str::to_owned))
            .unwrap_or_else(|| winc_editor::display_name(&entry.path).into_owned())
    }

    fn project_rows(&self) -> usize {
        ((self.layout.project_rail.h - ROW - 2.0 * PAD).max(0.0) / ROW).floor() as usize
    }

    fn project_row(&self, row: usize) -> Rect {
        let rail = self.layout.project_rail;
        Rect::new(
            rail.x + PAD,
            rail.y + PAD + row as f32 * ROW,
            rail.w - PAD * 2.0,
            ROW - 2.0,
        )
    }

    fn project_add_rect(&self) -> Rect {
        let rail = self.layout.project_rail;
        Rect::new(
            rail.x + PAD,
            rail.bottom() - ROW - PAD,
            rail.w - 2.0 * PAD,
            ROW,
        )
    }

    pub(in crate::app) fn project_hover_at(&self, x: f32, y: f32) -> Option<Hover> {
        let rail = self
            .project_rail
            .as_ref()
            .filter(|_| self.layout.project_rail.contains(x, y))?;
        if self.project_add_rect().contains(x, y) {
            return Some(Hover::ProjectRailAdd);
        }
        let row = (0..self.project_rows()).find(|row| self.project_row(*row).contains(x, y));
        Some(row.map_or(Hover::None, |row| {
            let index = row + rail.scroll;
            if index < rail.items.len() {
                Hover::ProjectRail(index)
            } else {
                Hover::None
            }
        }))
    }

    pub(crate) fn project_rail_tip(&self) -> Option<(Rect, String)> {
        let Hover::ProjectRail(index) = self.pointer.hover else {
            return None;
        };
        let rail = self.project_rail.as_ref()?;
        let row = index
            .checked_sub(rail.scroll)
            .filter(|row| *row < self.project_rows())?;
        let label = self.project_menu_label(index);
        let text = label.subtitle.map_or(label.title.clone(), |subtitle| {
            format!("{}\n{subtitle}", label.title)
        });
        Some((self.project_row(row), text))
    }

    pub(crate) fn reveal_active_project(&mut self) {
        let visible = self.project_rows();
        if let Some(rail) = &mut self.project_rail {
            rail.scroll = rail.scroll.min(rail.items.len().saturating_sub(visible));
            if let Some(selected) = rail.selected.filter(|_| visible > 0) {
                rail.scroll = rail
                    .scroll
                    .clamp(selected.saturating_sub(visible - 1), selected);
            }
        }
    }

    pub(in crate::app) fn scroll_project_rail(&mut self, delta: MouseScrollDelta) -> bool {
        let (x, y) = self.mouse();
        if !self.layout.project_rail.contains(x, y) {
            return false;
        }
        let rows = self.project_rows();
        if let Some(rail) = &mut self.project_rail {
            let steps = match delta {
                MouseScrollDelta::LineDelta(_, y) => y.round() as isize,
                MouseScrollDelta::PixelDelta(at) => at.y.signum() as isize,
            };
            rail.scroll = rail
                .scroll
                .saturating_add_signed(-steps)
                .min(rail.items.len().saturating_sub(rows));
            self.request_redraw();
        }
        true
    }

    pub(in crate::app) fn click_project_rail(
        &mut self,
        button: MouseButton,
        (x, y): (f32, f32),
    ) -> bool {
        let Some(rail) = self
            .project_rail
            .as_ref()
            .filter(|_| self.layout.project_rail.contains(x, y))
        else {
            return false;
        };
        if self.project_add_rect().contains(x, y) {
            if matches!(button, MouseButton::Left | MouseButton::Right) {
                self.open_context_menu(MenuTarget::ProjectRailAdd, (x, y));
            }
        } else if let Some(row) =
            (0..self.project_rows()).find(|row| self.project_row(*row).contains(x, y))
            && row + rail.scroll < rail.items.len()
        {
            let index = row + rail.scroll;
            match button {
                MouseButton::Left => self.project_action(Command::Select(index)),
                MouseButton::Right => {
                    self.open_context_menu(MenuTarget::ProjectRailEntry(index), (x, y))
                }
                _ => {}
            }
        }
        true
    }

    pub(in crate::app) fn run_project_menu(&mut self, command: MenuCommand, index: Option<usize>) {
        match command {
            MenuCommand::ProjectRailLocal => self.pick(Pick::OpenFolder),
            MenuCommand::ProjectRailRemote => self.open_remote_picker(),
            MenuCommand::ProjectRailRecent(index) => {
                if let Some(path) = self.state.recent.get(index).cloned() {
                    self.request_project_open(&path);
                }
            }
            MenuCommand::ProjectRailRecentEmpty => {}
            command => {
                let Some(index) = index else { return };
                let Some(item) = self
                    .project_rail
                    .as_ref()
                    .and_then(|rail| rail.items.get(index))
                else {
                    return;
                };
                match command {
                    MenuCommand::ProjectRailUp => self.project_action(Command::Move(index, false)),
                    MenuCommand::ProjectRailDown => self.project_action(Command::Move(index, true)),
                    MenuCommand::ProjectRailRemove => self.project_action(Command::Remove(index)),
                    MenuCommand::ProjectRailRename | MenuCommand::ProjectRailLabel => {
                        let label = command == MenuCommand::ProjectRailLabel;
                        let value = if label {
                            &item.entry.label
                        } else {
                            &item.entry.name
                        };
                        let mut field = TextField::default();
                        field.set_text(value.as_deref().unwrap_or_default());
                        let kind = crate::app::git::form::FormKind::RenameProjectRail(
                            item.entry.path.clone(),
                            label,
                        );
                        self.show_form_dialog(kind, field, crate::layout::DialogPart::Branch);
                    }
                    _ => {}
                }
            }
        }
    }

    pub(crate) fn draw_project_rail(&self, frame: &mut Frame<'_>) {
        let Some(rail) = &self.project_rail else {
            return;
        };
        let p = &self.palette;
        let rect = self.layout.project_rail;
        let icons_only = self.config.project_rail_icons_only == Some(true);
        let initials = Font::ui(self.fonts.initials);
        frame.rect_clipped(rect, crate::theme::RADIUS_ISLAND, p.sidebar_bg, rect);
        for (row, item) in rail
            .items
            .iter()
            .skip(rail.scroll)
            .take(self.project_rows())
            .enumerate()
        {
            let row_rect = self.project_row(row);
            let selected = rail.selected == Some(row + rail.scroll);
            if selected || self.pointer.hover == Hover::ProjectRail(row + rail.scroll) {
                let fill = if selected {
                    p.selection
                } else {
                    p.current_line
                };
                frame.rect_clipped(row_rect, 6.0, fill, rect);
            }
            let path = &item.entry.path;
            let name = self.rail_entry_name(&item.entry);
            let badge = p.project_badge(
                item.entry.label.as_deref().unwrap_or(&name),
                self.state.badge_color(path),
            );
            let icon_w = frame.measure(initials, &badge.initials) + 10.0;
            let icon_w = icon_w.max(22.0);
            let icon_area = if icons_only && item.connected.is_some() {
                Rect::new(row_rect.x, row_rect.y, (row_rect.w - 12.0).max(0.0), row_rect.h)
            } else {
                row_rect
            };
            let icon_x = if icons_only {
                icon_area.x + (icon_area.w - icon_w).max(0.0) / 2.0
            } else {
                row_rect.x + 4.0
            };
            let icon = Rect::new(icon_x, row_rect.y + 4.0, icon_w, 22.0);
            frame.rect_clipped(icon, 5.0, badge.background, rect);
            let badge_x = icon.x + (icon.w - frame.measure(initials, &badge.initials)) / 2.0;
            crate::view::caps_label(
                frame,
                self,
                self.fonts.initials,
                (badge_x, icon),
                &badge.initials,
                badge.text,
                rect,
            );
            if !icons_only {
                let text_x = icon.right() + 5.0;
                let width =
                    row_rect.right() - text_x - if item.connected.is_some() { 14.0 } else { 3.0 };
                let title = crate::view::ellipsize(frame, &name, self.fonts.ui, width);
                crate::view::ui_text(frame, self, text_x, row_rect, &title, p.text, rect);
            }
            if let Some(connected) = item.connected {
                let dot = Rect::new(row_rect.right() - 9.0, row_rect.y + 12.0, 6.0, 6.0);
                frame.rect_clipped(
                    dot,
                    3.0,
                    if connected { p.git_added } else { p.text_muted },
                    rect,
                );
                if !connected {
                    frame.rect_clipped(
                        dot.inset(1.0, 1.0),
                        2.0,
                        if selected { p.selection } else { p.sidebar_bg },
                        rect,
                    );
                }
            }
        }
        let add = self.project_add_rect();
        if self.pointer.hover == Hover::ProjectRailAdd {
            frame.rect_clipped(add, 6.0, p.current_line, rect);
        }
        if icons_only {
            let plus = "+";
            let x = add.x + (add.w - frame.measure(Font::ui(self.fonts.ui), plus)) / 2.0;
            crate::view::ui_text(frame, self, x, add, plus, p.text, rect);
        } else {
            crate::view::ui_text(frame, self, add.x + 9.0, add, "+", p.text, rect);
            crate::view::ui_text(
                frame,
                self,
                add.x + 24.0,
                add,
                t!("project-rail-open"),
                p.text,
                rect,
            );
        }
    }
}
