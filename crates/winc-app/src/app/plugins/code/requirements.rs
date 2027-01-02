//! 告知插件清单的 `requires` 所列程序的查找结果：请求 `winc/getRequirements` 与结果变化时的通知
//! `winc/requirementsChanged`。
//!
//! 查找与插件设置页相同，在项目所在的主机上进行，不运行程序。没有请求过的进程不查找，也不收到
//! 通知。

use std::path::{Path, PathBuf};

use winc_editor::format::{ProgramDirs, ToolPlace};

use super::place::file_fields;
use super::workspace::Receipt;
use super::*;
use crate::app::plugins::contributions::Bins;
use crate::app::plugins::requires::{Needs, RequiresFound};

const METHOD: &str = "winc/getRequirements";
/// 一个进程同时等待结果的 `winc/getRequirements` 请求数。
const MAX_READS: usize = 8;

/// 一个进程请求过的查找。
#[derive(Default)]
pub(super) struct Requirements {
    /// 等待结果的请求，应答只取决于收到请求时的工作区。
    waiting: Vec<(Json, Receipt)>,
    /// 正在进行的查找的编号和所在的目录，较早的查找的结果送回时丢弃。
    looking: Option<(u64, Option<PathBuf>)>,
    /// 最近一次查找的程序。
    needs: Needs,
    /// 最近告知进程的结果和告知时的工作区，换了工作区之后视为没有告知过。
    sent: Option<(Receipt, Json)>,
}

impl Requirements {
    /// 是否有请求在等待结果。
    pub(super) fn pending(&self) -> bool {
        !self.waiting.is_empty()
    }
}

/// `{requirements}`：各项程序的名称、是否找到和路径，无法查询时是否找到为 `null`。
fn list(needs: &Needs, found: &[Option<Option<PathBuf>>]) -> Json {
    let items = needs.iter().zip(found).map(|(need, found)| {
        let (path, remote) = file_fields(found.as_ref().and_then(Option::as_deref));
        Json::object([
            ("program", Json::String(need.wanted.name().to_owned())),
            (
                "found",
                (found.as_ref()).map_or(Json::Null, |path| Json::Bool(path.is_some())),
            ),
            ("path", path),
            ("remote", remote),
        ])
    });
    Json::object([("requirements", Json::Array(items.collect()))])
}

impl App {
    /// 在后台查找插件 `plugin` 需要的程序，查完后应答请求 `id`。在同一目录进行的查找共用结果。
    pub(super) fn code_get_requirements(&mut self, plugin: &str, id: Json, receipt: &Receipt) {
        let receipt = match receipt.bind(None) {
            Ok(receipt) => receipt,
            Err(lost) => return self.code_answer(plugin, id, METHOD, Err(lost)),
        };
        let dir = self.requires_dir();
        let Some(process) = self.code_process_mut(plugin) else {
            return;
        };
        let asked = process.requirements.get_or_insert_default();
        if asked.waiting.len() >= MAX_READS {
            return self.code_answer(plugin, id, METHOD, Err(host::busy(MAX_READS)));
        }
        asked.waiting.push((id, receipt));
        if (asked.looking.as_ref()).is_none_or(|(_, looked)| *looked != dir) {
            self.code_look_up_requirements(plugin);
        }
    }

    /// 为请求过结果的进程重新查找，`plugin` 有值时只限这个插件。
    pub(crate) fn code_recheck_requirements(&mut self, plugin: Option<&str>) {
        let asked: Vec<String> = (self.plugins.iter())
            .flat_map(|plugins| &plugins.code.running)
            .filter(|(id, process)| {
                process.requirements.is_some() && plugin.is_none_or(|plugin| plugin == *id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for plugin in asked {
            self.code_look_up_requirements(&plugin);
        }
    }

    /// 插件 `plugin` 的设置改变之后，引用设置的程序随之改变时重新查找。
    pub(super) fn code_requirement_settings_changed(&mut self, plugin: &str) {
        let needs = self.plugin_requirements(plugin).map(|(needs, _)| needs);
        let changed = (self.code_process_mut(plugin))
            .and_then(|process| process.requirements.as_ref())
            .is_some_and(|asked| Some(&asked.needs) != needs.as_ref());
        if changed {
            self.code_look_up_requirements(plugin);
        }
    }

    fn code_look_up_requirements(&mut self, plugin: &str) {
        let (needs, bins): (Needs, Bins) = self.plugin_requirements(plugin).unwrap_or_default();
        let dir = self.requires_dir();
        let request = self.plugin_runtime.command_runs.requires.next_request();
        let Some(asked) =
            (self.code_process_mut(plugin)).and_then(|process| process.requirements.as_mut())
        else {
            return;
        };
        asked.looking = Some((request, dir.clone()));
        asked.needs = Arc::clone(&needs);
        let Some(dir) = dir.filter(|_| !needs.is_empty()) else {
            return self.code_requirements_found(plugin, request, &vec![None; needs.len()]);
        };
        let formatter = self.format.formatter.clone();
        let plugin = plugin.to_owned();
        self.look_up_requires(move || {
            let wanted: Vec<_> = needs.iter().map(|need| need.wanted.clone()).collect();
            let dirs = bins
                .as_deref()
                .map_or(ProgramDirs::None, ProgramDirs::Listed);
            let place = ToolPlace::of(&dir);
            let found = formatter.locate_wanted(&place, (&dir, None::<&Path>), &wanted, dirs);
            RequiresFound::Code(plugin, request, found)
        });
    }

    /// 处理编号为 `request` 的查找的结果 `found`：应答等待的请求，没有有效的请求等待而结果与最近
    /// 告知的不同时发出 `winc/requirementsChanged`。
    ///
    /// 查找期间换了目录时不使用结果，有请求等待时在现在的目录重新查找。
    pub(in crate::app::plugins) fn code_requirements_found(
        &mut self,
        plugin: &str,
        request: u64,
        found: &[Option<Option<PathBuf>>],
    ) {
        let dir = self.requires_dir();
        let Some(plugins) = self.plugins.as_mut() else {
            return;
        };
        let code = &mut plugins.code;
        let Some(process) = code.running.get_mut(plugin) else {
            return;
        };
        let Some(asked) = process.requirements.as_mut() else {
            return;
        };
        let Some((_, looked)) = asked.looking.take_if(|(looking, _)| *looking == request) else {
            return;
        };
        if looked != dir {
            if asked.pending() {
                self.code_look_up_requirements(plugin);
            }
            return;
        }
        let result = list(&asked.needs, found);
        let waiting = std::mem::take(&mut asked.waiting);
        let answered = (waiting.iter().map(|(_, receipt)| receipt)).find(|receipt| receipt.valid());
        if let Some(receipt) = answered {
            asked.sent = Some((receipt.clone(), result.clone()));
        } else if !(asked.sent.as_ref())
            .is_some_and(|(receipt, sent)| receipt.valid() && *sent == result)
        {
            let receipt = code.source.capture().bind(None).ok();
            asked.sent = receipt.map(|receipt| (receipt, result.clone()));
            let body = messages::notification("winc/requirementsChanged", result.clone());
            process.send(body, Instant::now());
        }
        for (id, receipt) in waiting {
            self.code_session_answer(plugin, id, METHOD, Ok(result.clone()), Some(receipt));
        }
    }
}
