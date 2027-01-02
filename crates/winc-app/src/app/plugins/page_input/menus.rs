//! 页面节点的右键菜单：树形列表的一项或有标识的容器由插件给出菜单，选中的项以
//! `winc/nodeMenu` 告知插件。

use super::super::code::menus::PageMenu;
use super::super::pages::Pick;
use super::super::sidebar_pages::PageTabSymbol;
use super::*;
use crate::app::hits::PageContext;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

/// 弹出的节点菜单。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NodeMenu {
    doc: DocumentId,
    /// 节点的标识。
    id: Arc<str>,
    /// 菜单属于树形列表的一项时，该项的标识。
    item: Option<Arc<str>>,
    /// 弹出时的各项。
    menu: PageMenu,
}

impl NodeMenu {
    /// 各菜单项。
    pub(in crate::app) fn entries(&self) -> Vec<MenuEntry> {
        self.menu
            .iter()
            .enumerate()
            .map(|(at, item)| MenuEntry::Item(MenuCommand::PageOption(at), !item.disabled))
            .collect()
    }

    /// 第 `at` 项的标题。
    pub(in crate::app) fn title(&self, at: usize) -> &str {
        self.menu.get(at).map_or("", |item| &item.title)
    }

    /// 第 `at` 项的图标。
    pub(in crate::app) fn icon(&self, at: usize) -> Option<PageTabSymbol> {
        self.menu.get(at)?.icon.clone().map(PageTabSymbol::of)
    }
}

impl App {
    /// 在页面 `doc` 的 (`x`, `y`) 处点击右键时的菜单，没有时为 `None`。
    ///
    /// 列表的行有菜单时先选中这一行，它已在选区中时选区不变。其余位置依次为图片、选中的文字和
    /// 所在容器的菜单，选中的文字不在有菜单的容器内时容器优先。
    pub(in crate::app) fn page_context_target(
        &mut self,
        doc: DocumentId,
        x: f32,
        y: f32,
    ) -> Option<MenuTarget> {
        let hit = self
            .page_hit_index(x, y)
            .and_then(|index| self.page_hit_at(index, (x, y)));
        if let Some((_, hit)) = &hit {
            if let Some(row) = self.page_tree_row(hit)
                && let Some(menu) = self.tree_row_menu(row)
            {
                return Some(menu);
            }
            if let HitKind::Field(background) = hit.kind {
                return (self.code_box_menu(hit, background, (x, y)))
                    .or_else(|| self.page_copy_target(doc));
            }
        }
        // 浮层即使没有菜单，也会遮住下方的图片和容器。
        let layer = self.hits.page_popover_at(x, y);
        let hits = &self.hits.page_contexts;
        let hits = layer.map_or(hits.as_slice(), |layer| &hits[layer.contexts.clone()]);
        let target = hits
            .iter()
            .find(|(rect, owner, _)| *owner == doc && rect.contains(x, y));
        match target.map(|(_, _, hit)| hit) {
            Some(PageContext::Image(source)) => Some(MenuTarget::PageImage(doc, source.clone())),
            Some(PageContext::Menu(id)) => self.box_menu(doc, id),
            None if layer.is_some() => None,
            _ => self.page_copy_target(doc),
        }
    }

    /// 代码框 `hit` 有可用的语言操作时的菜单。点在选区之外时先把光标移到点击处。
    fn code_box_menu(
        &mut self,
        hit: &PageHit,
        background: Option<PaneId>,
        (x, y): (f32, f32),
    ) -> Option<MenuTarget> {
        self.code_box_commands(hit.doc, &hit.id)?;
        if !self.focus_drawn_field(hit, background) {
            return None;
        }
        let field = &mut self.focused_page_field()?.field;
        let at = field.view.position_at_point(x, y);
        let (from, to) = field.selection();
        if !(from..to).contains(&at) {
            field.set_caret(at, false);
            self.reset_blink();
        }
        self.sync_code_boxes();
        let (page, instance) = self.current_page_field_identity()?;
        Some(MenuTarget::CodeBox(page, instance))
    }

    /// 列表的一行 `row` 的菜单，有菜单时选中这一行。
    fn tree_row_menu(&mut self, row: PageItem) -> Option<MenuTarget> {
        let (doc, id, item) = row;
        let (tree, at, state) = self.plugin_page(doc)?.visible_tree_item(&id, &item)?;
        let menu = tree.menu(at)?.clone();
        if !state.picked(at) {
            self.pick_tree_row(doc, &id, tree.clone(), at, Pick::Only);
        }
        Some(MenuTarget::PageNode(Arc::new(NodeMenu {
            doc,
            id,
            item: Some(item),
            menu,
        })))
    }

    /// 容器内选中了文字时，优先提供复制菜单。
    fn box_menu(&self, doc: DocumentId, id: &Arc<str>) -> Option<MenuTarget> {
        let page = self.plugin_page(doc)?;
        let menu = page.node_menu(id, None)?.clone();
        if let PageState::Ready(tree) = &page.state
            && let Some(selection) = &page.view.selection
            && !selection.range().is_empty()
            && selection.target.inside(tree, id)
        {
            return self.page_copy_target(doc);
        }
        let id = Arc::clone(id);
        Some(MenuTarget::PageNode(Arc::new(NodeMenu {
            doc,
            id,
            item: None,
            menu,
        })))
    }

    /// 选中了节点菜单 `menu` 的第 `at` 项：节点仍显示着且仍有这一项时告知插件。
    pub(in crate::app) fn page_menu_chosen(&mut self, menu: &NodeMenu, at: usize) {
        let Some(chosen) = menu.menu.get(at).filter(|_| self.page_visible(menu.doc)) else {
            return;
        };
        let event = PageEvent::NodeMenu {
            id: menu.id.to_string(),
            item: menu.item.as_ref().map(ToString::to_string),
            entry: chosen.id.to_string(),
        };
        if (self.plugin_page(menu.doc)).is_some_and(|page| page.accepts_action(&event)) {
            self.page_interaction(Some(menu.doc));
            self.send_page_event(menu.doc, event);
        }
    }
}
