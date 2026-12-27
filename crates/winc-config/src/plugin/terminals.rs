//! 插件提供的终端入口（`contributes.terminals`）：在终端面板的「+」菜单中列出，也可以设为
//! 新建终端的默认入口。入口要么在终端标签中运行一条命令行，要么打开插件的停靠页面。

use std::collections::BTreeSet;

use crate::Json;

use super::Page;
use super::issue::{
    Expected, Issue, Reason, Report, optional_bool, optional_text, text_field, unknown_keys,
};
use super::keys::TERMINAL_FIELDS;

/// 单个插件最多声明的终端入口数。
pub const MAX_TERMINALS: usize = 32;

/// 插件声明的一个终端入口。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    /// 插件内的入口标识。
    pub id: String,
    /// 菜单和标签上显示的名字。
    pub title: String,
    /// 在终端标签中运行的命令行，分词同 `terminal.shells`；页面入口为 `None`。
    pub command: Option<String>,
    /// 作为终端停靠页面标签打开的页面标识；命令行入口为 `None`。
    pub page: Option<String>,
    /// 是否作为终端面板「+」按钮的默认入口。有多个插件声明默认入口时只采用第一个。
    pub default: bool,
}

impl Terminal {
    fn parse(item: &Json, notes: &mut Vec<Issue>) -> Result<Self, Issue> {
        if item.as_object().is_none() {
            return Err(Reason::Type(Expected::Object).into());
        }
        notes.extend(unknown_keys(item, TERMINAL_FIELDS));
        let id = super::local_id(item)?;
        let title = text_field(item, "title")?;
        let command = optional_text(item, "command")?;
        let page = optional_text(item, "page")?;
        let default = optional_bool(item, "default")?.unwrap_or(false);
        match (&command, &page) {
            (Some(_), Some(_)) => {
                return Err(Issue::from(Reason::Exclusive("command")).at("page"));
            }
            (None, None) => return Err(Reason::NeedsOne(&["command", "page"]).into()),
            _ => {}
        }
        Ok(Self {
            id,
            title,
            command,
            page,
            default,
        })
    }
}

/// 解析 `contributes.terminals`，`pages` 是本插件有效的页面。
pub(super) fn parse_all(contributes: &Json, pages: &[Page], report: &mut Report) -> Vec<Terminal> {
    let mut ids = BTreeSet::new();
    let mut count = 0;
    super::items(contributes, "terminals", report, |item, notes| {
        count += 1;
        if count > MAX_TERMINALS {
            return Err(Reason::Limit(MAX_TERMINALS).into());
        }
        let terminal = Terminal::parse(item, notes)?;
        if !ids.insert(terminal.id.clone()) {
            return Err(
                Issue::from(Reason::Duplicate(super::issue::quoted(&terminal.id))).at("id"),
            );
        }
        if let Some(page) = &terminal.page {
            let Some(own) = pages.iter().find(|each| each.id == *page) else {
                return Err(Issue::from(Reason::UnknownPage(page.clone())).at("page"));
            };
            if !own.dock {
                return Err(Issue::from(Reason::NotDockPage(page.clone())).at("page"));
            }
        }
        Ok(terminal)
    })
}
