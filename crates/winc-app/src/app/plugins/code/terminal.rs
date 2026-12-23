//! 代码插件在内置终端中启动程序的请求：`winc/runInTerminal`。
//!
//! 权限、工作目录与参数校验与 `winc/run` 保持一致，并要求近期有用户操作（交互窗口内）；
//! 不接受任意环境变量，避免绕过程序查找权限。

use std::path::PathBuf;
use std::time::Instant;

use winc_config::plugin::{Permission, permits_direct};
use winc_config::{Json, RunConfig};

use super::host::{DENIED, FAILED, MAX_ARGS, Place, UNREACHABLE};
use super::messages::{MAX_TITLE, Reason, Request, plain};
use super::place::{FileRef, read_file_ref};
use super::workspace::Receipt;
use super::*;
use crate::app::terminal::run::RunEntry;

/// 运行前需要保存的文档范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum TerminalSave {
    /// 不保存。
    #[default]
    None,
    /// 保存当前活动文档（须在插件文件权限范围内）。
    File,
    /// 保存所有已修改且在插件文件权限范围内的文档。
    All,
}

/// `winc/runInTerminal` 的参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RunInTerminalRequest {
    /// 程序与参数原文，至少一项，不含 shell 展开。
    pub(super) argv: Vec<String>,
    /// 工作目录；为 `None` 时使用工作区根目录。
    pub(super) cwd: Option<FileRef>,
    /// 终端标签名；同插件同目录同名时复用或重启标签。
    pub(super) name: Option<String>,
    /// 启动前的保存策略。
    pub(super) save: TerminalSave,
}

/// 解析 `winc/runInTerminal` 的参数，在读取线程中调用。
pub(super) fn run_in_terminal(params: &Json) -> Result<Request, Reason> {
    const METHOD: &str = "winc/runInTerminal";
    let bad = |field| Reason::BadParams {
        method: METHOD,
        field,
    };
    let argv = (params.get("argv").and_then(Json::as_array))
        .filter(|argv| (1..=MAX_ARGS).contains(&argv.len()))
        .ok_or_else(|| bad("argv"))?;
    let argv = (argv.iter())
        .map(|arg| {
            arg.as_str()
                .filter(|s| !s.contains('\0'))
                .map(str::to_owned)
        })
        .collect::<Option<Vec<_>>>()
        .filter(|argv| !argv[0].is_empty())
        .ok_or_else(|| bad("argv"))?;
    let cwd = match params.get("cwd") {
        None | Some(Json::Null) => None,
        Some(cwd) => Some(read_file_ref(cwd, METHOD, Some("cwd"))?),
    };
    let name = match params.get("name") {
        None | Some(Json::Null) => None,
        Some(Json::String(text)) => {
            let trimmed = plain(text, MAX_TITLE, false).trim().to_owned();
            (!trimmed.is_empty()).then_some(trimmed)
        }
        Some(_) => return Err(bad("name")),
    };
    let save = match params.get("save") {
        None | Some(Json::Null) => TerminalSave::None,
        Some(Json::String(kind)) => match kind.as_str() {
            "none" => TerminalSave::None,
            "file" => TerminalSave::File,
            "all" => TerminalSave::All,
            _ => return Err(bad("save")),
        },
        Some(_) => return Err(bad("save")),
    };
    Ok(Request::RunInTerminal(RunInTerminalRequest {
        argv,
        cwd,
        name,
        save,
    }))
}

/// 检查 `grants` 是否允许以原文 `argv` 直接启动程序，规则与 `winc/run` 一致（拒绝含
/// `${plugin:dir}` 的授权）。
fn permitted(grants: &[Permission], argv: &[String], windows: bool) -> bool {
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    grants.iter().any(|grant| {
        if let Permission::Invocation { command, args } = grant
            && std::iter::once(command)
                .chain(args)
                .any(|word| word.contains("${plugin:dir}"))
        {
            return false;
        }
        permits_direct(std::slice::from_ref(grant), program, args, windows)
    })
}

impl App {
    /// 处理代码插件的 `winc/runInTerminal` 请求。
    pub(super) fn code_run_in_terminal(
        &mut self,
        plugin: &str,
        id: Json,
        method: &'static str,
        request: RunInTerminalRequest,
        received: Instant,
        receipt: &Receipt,
    ) {
        let reply = self.run_plugin_in_terminal(plugin, request, received, receipt);
        self.send_code_answer(plugin, id, method, reply, Some(receipt.clone()), true);
    }

    fn run_plugin_in_terminal(
        &mut self,
        plugin: &str,
        request: RunInTerminalRequest,
        received: Instant,
        receipt: &Receipt,
    ) -> Result<Json, (i32, String)> {
        let current = self
            .plugins
            .as_ref()
            .is_some_and(|p| receipt.current(&p.code, self.editor.root()));
        if !current {
            return Err((UNREACHABLE, t!("plugin-log-code-unreachable").to_owned()));
        }
        let Some(grants) = self
            .contributions()
            .and_then(|all| all.code.get(plugin))
            .map(|code| Arc::clone(&code.grants))
        else {
            return Err((DENIED, t!("plugin-log-code-denied").to_owned()));
        };
        let interacted = self
            .plugins
            .as_mut()
            .and_then(|p| p.code.running.get_mut(plugin))
            .is_some_and(|process| process.take_interaction(received));
        if !interacted {
            return Err((
                super::editor::NO_INTERACTION,
                t!(
                    "plugin-log-code-no-interaction",
                    method = "winc/runInTerminal"
                ),
            ));
        }
        if !self.terminal_enabled() {
            return Err((FAILED, t!("plugin-log-code-terminal-disabled").to_owned()));
        }
        let place = self.code_run_place(request.cwd.as_ref())?;
        let folder: PathBuf = match &place {
            Place::Remote(dir) => {
                if request.cwd.is_some() && !grants.contains(&Permission::AllFiles) {
                    let Some(root) = self.editor.root() else {
                        return Err((DENIED, t!("plugin-log-code-denied").to_owned()));
                    };
                    if !scope::inside(dir, root)
                        || dir
                            .components()
                            .any(|part| part == std::path::Component::ParentDir)
                    {
                        return Err((DENIED, t!("plugin-log-code-denied").to_owned()));
                    }
                }
                dir.clone()
            }
            Place::Local(Some(dir)) => {
                if request.cwd.is_some() && !grants.contains(&Permission::AllFiles) {
                    let Some(root) = self.workspace_root_for(dir) else {
                        return Err((DENIED, t!("plugin-log-code-denied").to_owned()));
                    };
                    if dir
                        .components()
                        .any(|part| part == std::path::Component::ParentDir)
                    {
                        return Err((DENIED, t!("plugin-log-code-denied").to_owned()));
                    }
                    let Ok(real_root) = winc_config::files::canonicalize(&root) else {
                        return Err((DENIED, t!("plugin-log-code-denied").to_owned()));
                    };
                    let Ok(real_dir) = winc_config::files::canonicalize(dir) else {
                        return Err((DENIED, t!("plugin-log-code-denied").to_owned()));
                    };
                    if !winc_backend::fs::path_inside(&real_dir, &real_root) {
                        return Err((DENIED, t!("plugin-log-code-denied").to_owned()));
                    }
                    real_dir
                } else {
                    dir.clone()
                }
            }
            Place::Local(None) => self
                .editor
                .root()
                .map(Path::to_path_buf)
                .or_else(crate::app::workspace::picker::home_dir)
                .ok_or_else(|| (UNREACHABLE, t!("plugin-log-code-unreachable").to_owned()))?,
        };
        let is_windows = if winc_backend::is_remote(&folder) {
            crate::app::plugins::program_platform(Some(&folder))
                == Some(winc_config::plugin::Platform::Windows)
        } else {
            cfg!(windows)
        };
        if !permitted(&grants, &request.argv, is_windows) {
            return Err((DENIED, t!("plugin-log-code-denied").to_owned()));
        }
        self.save_before_terminal_run(&grants, request.save)?;

        let name = request.name.unwrap_or_else(|| {
            std::path::Path::new(&request.argv[0])
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&request.argv[0])
                .to_owned()
        });
        let command = self.quote_terminal_program(&folder, &request.argv[0]);
        let args = request.argv[1..].to_vec();
        let entry = RunEntry {
            folder,
            config: RunConfig {
                name,
                command,
                args,
                cwd: None,
                ..RunConfig::default()
            },
            detected: false,
            install: None,
            plugin: None,
            code_plugin: Some(plugin.to_owned()),
            debug: false,
        };
        self.start_run(entry);
        Ok(Json::object([("started", Json::Bool(true))]))
    }

    fn save_before_terminal_run(
        &mut self,
        grants: &[Permission],
        save: TerminalSave,
    ) -> Result<(), (i32, String)> {
        if save == TerminalSave::None {
            return Ok(());
        }
        let roots = super::super::file_pages::editor_roots(&self.editor);
        let ids: Vec<DocumentId> = match save {
            TerminalSave::None => Vec::new(),
            TerminalSave::File => self
                .editor
                .active()
                .filter(|doc| {
                    doc.is_dirty()
                        && doc.path.is_some()
                        && scope::path_visible(grants, roots, doc.path.as_deref()).is_some()
                })
                .map(|doc| doc.id)
                .into_iter()
                .collect(),
            TerminalSave::All => self
                .editor
                .documents
                .iter()
                .filter(|doc| {
                    doc.is_dirty()
                        && doc.path.is_some()
                        && scope::path_visible(grants, roots, doc.path.as_deref()).is_some()
                })
                .map(|doc| doc.id)
                .collect(),
        };
        for doc_id in ids {
            if !self.write_document(doc_id, None, true) {
                return Err((
                    FAILED,
                    t!("plugin-log-code-terminal-save-failed").to_owned(),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_in_terminal_enforces_interaction_and_permissions_and_launches() {
        let dir = tempfile::tempdir().unwrap();
        let root = winc_config::files::canonicalize(dir.path()).unwrap();
        let file = root.join("script.json");
        winc_backend::fs::write(&file, b"{\n  \"dev\": \"echo ok\"\n}\n").unwrap();

        let config = Config {
            terminal_enabled: Some(true),
            ..Config::default()
        };
        let mut app = App::for_test(Editor::default(), config);
        app.plugins = Some(Box::default());
        app.editor.workspace = Some(winc_editor::Workspace::open(&root).unwrap());
        app.open_path(&file);
        app.run(winc_editor::Command::Insert(" ".into()));
        let doc_id = app.editor.active().unwrap().id;

        let plugin = "acme.runner";
        app.code_fake_grants(
            plugin,
            &[
                Permission::AllFiles,
                Permission::Invocation {
                    command: "echo".into(),
                    args: Vec::new(),
                },
            ],
        );
        app.code_fake_start(plugin, "test");

        // Without user interaction, winc/runInTerminal returns -32004.
        app.code_message(
            plugin,
            r#"{"id":1,"method":"winc/runInTerminal","params":{"argv":["echo","hi"]}}"#,
        );
        let reply = Json::parse(&app.code_fake_sent(plugin).pop().unwrap()).unwrap();
        assert_eq!(
            reply
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(Json::as_number),
            Some(f64::from(super::super::editor::NO_INTERACTION))
        );
        assert!(app.terminal.queued_run_configs().is_empty());

        // Grant interaction, then try an unapproved command -> -32010 DENIED.
        app.code_interacted(plugin);
        app.code_message(
            plugin,
            r#"{"id":2,"method":"winc/runInTerminal","params":{"argv":["forbidden","arg"]}}"#,
        );
        let reply = Json::parse(&app.code_fake_sent(plugin).pop().unwrap()).unwrap();
        assert_eq!(
            reply
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(Json::as_number),
            Some(f64::from(DENIED))
        );
        assert!(app.terminal.queued_run_configs().is_empty());

        // Grant interaction and run an approved command with save:"file".
        assert!(app.editor.document(doc_id).unwrap().is_dirty());
        app.code_interacted(plugin);
        app.code_message(
            plugin,
            r#"{"id":3,"method":"winc/runInTerminal","params":{"argv":["echo","hello world"],"name":"dev","save":"file"}}"#,
        );
        let reply = Json::parse(&app.code_fake_sent(plugin).pop().unwrap()).unwrap();
        assert_eq!(
            reply
                .get("result")
                .and_then(|r| r.get("started"))
                .and_then(Json::as_bool),
            Some(true)
        );
        assert!(!app.editor.document(doc_id).unwrap().is_dirty());
        let queued = app.terminal.queued_run_configs();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].name, "dev");
        assert_eq!(queued[0].args, vec!["hello world"]);
    }
}
