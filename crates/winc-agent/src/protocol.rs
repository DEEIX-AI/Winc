//! Stable v2 messages used by the Codex integration.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::*;

pub(super) const MAX_MESSAGE: usize = 256 * 1024;
pub(super) const MAX_OUTPUT: usize = 24 * 1024;
const MAX_REVIEW: usize = 24 * 1024;
const MAX_FILES: usize = 256;
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

pub(super) fn append(text: &mut String, value: &str, limit: usize) {
    text.push_str(crate::prefix(value, limit.saturating_sub(text.len())));
}

fn turn_input(text: String, images: &[std::sync::Arc<[u8]>]) -> Vec<Value> {
    let mut input = Vec::new();
    if !text.is_empty() || images.is_empty() {
        input.push(json!({"type": "text", "text": text, "text_elements": []}));
    }
    const BASE64: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for image in images {
        let mut url = String::with_capacity(22 + image.len().div_ceil(3) * 4);
        url.push_str("data:image/png;base64,");
        for chunk in image.chunks(3) {
            let bits = chunk
                .iter()
                .fold(0_u32, |bits, &byte| bits << 8 | u32::from(byte))
                << (8 * (3 - chunk.len()));
            for index in 0..4 {
                url.push(if index <= chunk.len() {
                    char::from(BASE64[((bits >> (18 - index * 6)) & 63) as usize])
                } else {
                    '='
                });
            }
        }
        input.push(json!({"type": "image", "url": url}));
    }
    input
}

fn bounded(value: &str, limit: usize) -> String {
    crate::prefix(value, limit).to_owned()
}

fn rate_limits(value: &Value) -> Vec<RateLimitWindow> {
    let bucket = value["rateLimitsByLimitId"]
        .get("codex")
        .unwrap_or(&value["rateLimits"]);
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let window = &bucket[key];
            let used = window["usedPercent"].as_f64()?;
            Some(RateLimitWindow {
                minutes: window["windowDurationMins"].as_u64()?,
                remaining: (100.0 - used).clamp(0.0, 100.0),
                resets_at: window["resetsAt"].as_u64(),
            })
        })
        .collect()
}

fn string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn key(params: &Value) -> Option<TurnKey> {
    Some(TurnKey {
        session: string(&params["threadId"])?,
        turn: string(&params["turnId"])?,
    })
}

fn session(thread: &Value) -> Option<Session> {
    Some(Session {
        id: string(&thread["id"])?,
        cwd: PathBuf::from(thread["cwd"].as_str()?),
        title: bounded(
            thread["name"]
                .as_str()
                .filter(|name| !name.trim().is_empty())
                .or(thread["preview"].as_str())
                .unwrap_or_default(),
            512,
        ),
        model: string(&thread["model"]),
        effort: string(&thread["reasoningEffort"]),
    })
}

fn model(value: &Value) -> Option<Model> {
    let id = string(&value["model"])?;
    Some(Model {
        name: string(&value["displayName"]).unwrap_or_else(|| id.clone()),
        id,
        efforts: array(&value["supportedReasoningEfforts"])
            .iter()
            .filter_map(|effort| string(&effort["reasoningEffort"]))
            .collect(),
        default_effort: string(&value["defaultReasoningEffort"]),
        is_default: value["isDefault"] == true,
    })
}

fn skills(result: &Value) -> Vec<SlashCommand> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |entry: &Value| {
        if out.len() >= 256 || entry["enabled"].as_bool() == Some(false) {
            return;
        }
        let Some(raw) = entry["name"].as_str() else {
            return;
        };
        let name = raw.trim().trim_start_matches(['$', '/']);
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            return;
        }
        let name = bounded(name, 128);
        if !seen.insert(name.to_ascii_lowercase()) {
            return;
        }
        let description = entry["shortDescription"]
            .as_str()
            .or_else(|| entry["interface"]["shortDescription"].as_str())
            .or_else(|| entry["description"].as_str())
            .map(str::trim)
            .unwrap_or_default();
        out.push(SlashCommand {
            name,
            description: bounded(description, 512),
            input_hint: None,
        });
    };
    for entry in array(&result["data"]) {
        if let Some(nested) = entry["skills"].as_array() {
            for item in nested {
                push(item);
            }
        } else {
            push(entry);
        }
    }
    for item in array(&result["skills"]) {
        push(item);
    }
    out
}

fn changes(value: &Value) -> (Vec<PathBuf>, String, Vec<Option<LineChanges>>) {
    let mut paths = Vec::new();
    let mut patch = String::new();
    let mut stats = Vec::new();
    for change in array(value).iter().take(MAX_FILES) {
        if let Some(path) = change["path"].as_str() {
            paths.push(PathBuf::from(path));
            stats.push(line_changes(change));
            append(&mut patch, path, MAX_OUTPUT);
            append(&mut patch, "\n", MAX_OUTPUT);
        }
        append(
            &mut patch,
            change["diff"].as_str().unwrap_or_default(),
            MAX_OUTPUT,
        );
        append(&mut patch, "\n", MAX_OUTPUT);
    }
    (paths, patch, stats)
}

fn line_changes(change: &Value) -> Option<LineChanges> {
    let patch = change["diff"].as_str()?;
    let mut stat = LineChanges::default();
    match change["kind"]["type"].as_str()? {
        "add" => stat.added = patch.lines().count(),
        "delete" => stat.removed = patch.lines().count(),
        "update" => {
            let mut in_hunk = false;
            for line in patch.lines() {
                match line.as_bytes().first() {
                    Some(b'@') if line.starts_with("@@ ") => in_hunk = true,
                    Some(b'+') if in_hunk => stat.added += 1,
                    Some(b'-') if in_hunk => stat.removed += 1,
                    Some(b' ' | b'\\') if in_hunk => {}
                    _ => in_hunk = false,
                }
            }
        }
        _ => return None,
    }
    Some(stat)
}

fn is_commentary(value: &Value) -> bool {
    value["type"] == "agentMessage" && value["phase"] == "commentary"
}

fn item(value: &Value) -> Option<Item> {
    let id = string(&value["id"])?;
    let mut text = String::new();
    let mut output = String::new();
    let mut files = Vec::new();
    let mut file_stats = Vec::new();
    let kind = match value["type"].as_str()? {
        "userMessage" => {
            for part in array(&value["content"]) {
                if let Some(part) = part["text"].as_str() {
                    append(&mut text, part, MAX_MESSAGE);
                }
            }
            ItemKind::User
        }
        "agentMessage" | "plan" => {
            text = bounded(value["text"].as_str().unwrap_or_default(), MAX_MESSAGE);
            if value["type"] == "plan" {
                ItemKind::Plan
            } else if is_commentary(value) {
                ItemKind::Commentary
            } else {
                ItemKind::Message
            }
        }
        "enteredReviewMode" => {
            text = bounded(value["review"].as_str().unwrap_or_default(), MAX_OUTPUT);
            ItemKind::Commentary
        }
        "exitedReviewMode" => {
            text = bounded(value["review"].as_str().unwrap_or_default(), MAX_MESSAGE);
            ItemKind::Message
        }
        "contextCompaction" => {
            text = bounded(value["text"].as_str().unwrap_or_default(), MAX_OUTPUT);
            ItemKind::Compaction
        }
        "commandExecution" => {
            text = bounded(value["command"].as_str().unwrap_or_default(), MAX_OUTPUT);
            output = bounded(
                value["aggregatedOutput"].as_str().unwrap_or_default(),
                MAX_OUTPUT,
            );
            command_kind(&value["commandActions"], &text)
        }
        "fileChange" => {
            (files, output, file_stats) = changes(&value["changes"]);
            for path in &files {
                append(&mut text, &path.to_string_lossy(), MAX_OUTPUT);
                append(&mut text, "\n", MAX_OUTPUT);
            }
            ItemKind::FileChange
        }
        "mcpToolCall" | "dynamicToolCall" | "collabAgentToolCall" | "webSearch" => {
            text = bounded(
                value["tool"]
                    .as_str()
                    .or(value["query"].as_str())
                    .unwrap_or_default(),
                MAX_OUTPUT,
            );
            if let Some(server) = value["server"].as_str() {
                text = bounded(&format!("{server} / {text}"), MAX_OUTPUT);
            }
            if let Some(result) = [
                "error",
                "result",
                "agentsStates",
                "agentStatuses",
                "contentItems",
            ]
            .into_iter()
            .find_map(|name| value.get(name).filter(|v| !v.is_null()))
            {
                output = bounded(
                    &serde_json::to_string_pretty(result).unwrap_or_default(),
                    MAX_OUTPUT,
                );
            }
            if value["type"] == "collabAgentToolCall" {
                ItemKind::Subagent
            } else {
                ItemKind::Tool
            }
        }
        _ => return None,
    };
    Some(Item {
        id,
        kind,
        text,
        output,
        status: bounded(value["status"].as_str().unwrap_or_default(), 64),
        files,
        file_stats,
    })
}

fn command_kind(actions: &Value, command: &str) -> ItemKind {
    let actions = array(actions);
    if !actions.is_empty() && actions.iter().all(|action| action["type"] == "read") {
        return ItemKind::Read;
    }
    if !actions.is_empty()
        && actions
            .iter()
            .all(|action| matches!(action["type"].as_str(), Some("search" | "listFiles")))
    {
        return ItemKind::Search;
    }
    let mut words = command.split_whitespace();
    match (words.next(), words.next()) {
        (Some("cargo" | "go" | "npm" | "pnpm" | "yarn" | "mvn"), Some("test"))
        | (Some("pytest" | "vitest" | "jest"), _) => ItemKind::Test,
        _ => ItemKind::Command,
    }
}

fn turn(session: &str, value: &Value) -> Option<Turn> {
    let status = match value["status"].as_str()? {
        "inProgress" => TurnStatus::Running,
        "completed" => TurnStatus::Completed,
        "interrupted" => TurnStatus::Interrupted,
        "failed" => TurnStatus::Failed,
        _ => return None,
    };
    Some(Turn {
        key: TurnKey {
            session: session.to_owned(),
            turn: string(&value["id"])?,
        },
        status,
        items: array(&value["items"]).iter().filter_map(item).collect(),
    })
}

fn turns_page(session: &str, result: &Value) -> Option<(Vec<Turn>, Option<String>)> {
    let turns = result["data"]
        .as_array()?
        .iter()
        .rev()
        .filter_map(|value| turn(session, value))
        .collect();
    Some((turns, string(&result["nextCursor"])))
}

#[derive(Debug)]
pub(super) enum Reply {
    RateLimits,
    Initialize,
    Account,
    Session,
    VerifySession(String),
    Resume,
    Recent(Session),
    Older(String),
    History,
    Models,
    Skills,
    Send(String),
    Steer(TurnKey),
    Stop,
    Compact,
    RenameSession(String, String),
    ArchiveSession(String),
    ForkSession,
    Review(String),
}

struct PendingApproval {
    wire_id: Value,
    expires: Instant,
    turn: TurnKey,
    kind: ApprovalKind,
    permissions: Value,
    reviewable: bool,
    decisions: Vec<ApprovalDecision>,
    file: Option<(String, String, String)>,
}

#[derive(Default)]
pub(super) struct Protocol {
    approvals: HashMap<u64, PendingApproval>,
    loaded: HashSet<String>,
    commentary: HashSet<(TurnKey, String)>,
    // Some servers send the file item before its approval request, others publish a patch update.
    file_reviews: HashMap<(TurnKey, String), String>,
}

impl Protocol {
    pub(super) fn command(
        &mut self,
        id: u64,
        cmd: Command,
        root: &Path,
    ) -> Result<(Value, Option<Reply>), Failure> {
        let (method, params, reply) = match cmd {
            Command::NewSession => (
                "thread/start",
                json!({"cwd": root, "approvalPolicy": "on-request", "approvalsReviewer": "user", "sandbox": "workspace-write"}),
                Reply::Session,
            ),
            Command::Resume(session) => (
                "thread/read",
                json!({"threadId": session, "includeTurns": false}),
                Reply::VerifySession(session),
            ),
            Command::Older { session, cursor } if self.loaded.contains(&session) => (
                "thread/turns/list",
                json!({"threadId": session, "cursor": cursor, "limit": 16, "sortDirection": "desc", "itemsView": "full"}),
                Reply::Older(session),
            ),
            Command::History(cursor) => (
                "thread/list",
                json!({"cwd": root, "limit": 25, "cursor": cursor}),
                Reply::History,
            ),
            Command::RateLimits => ("account/rateLimits/read", json!({}), Reply::RateLimits),
            Command::Models(cursor) => (
                "model/list",
                json!({"cursor": cursor, "includeHidden": false}),
                Reply::Models,
            ),
            Command::Skills => (
                "skills/list",
                json!({"cwds": [root], "forceReload": false}),
                Reply::Skills,
            ),
            Command::Send {
                session,
                text,
                images,
                model,
                effort,
                permissions,
                plan_mode,
            } if self.loaded.contains(&session) => {
                use crate::PermissionMode;
                let (approval, reviewer, sandbox, wire_text) = if plan_mode {
                    let wire_text = if text.trim().is_empty() {
                        "Plan mode: analyze the workspace and propose a clear step-by-step plan without modifying files.".to_owned()
                    } else {
                        format!(
                            "Plan mode: analyze the workspace and propose a clear step-by-step plan without modifying files.\n\n{text}"
                        )
                    };
                    (
                        "on-request",
                        "user",
                        json!({"type": "readOnly"}),
                        wire_text,
                    )
                } else {
                    let (approval, reviewer) = match permissions {
                        PermissionMode::Ask => ("on-request", "user"),
                        PermissionMode::AutoReview => ("on-request", "auto_review"),
                        PermissionMode::FullAccess => ("never", "user"),
                    };
                    let sandbox = if permissions == PermissionMode::FullAccess {
                        json!({"type": "dangerFullAccess"})
                    } else {
                        json!({"type": "workspaceWrite", "networkAccess": false})
                    };
                    (approval, reviewer, sandbox, text)
                };
                (
                    "turn/start",
                    json!({
                        "threadId": session, "cwd": root, "model": model, "effort": effort,
                        "approvalPolicy": approval, "approvalsReviewer": reviewer,
                        "sandboxPolicy": sandbox,
                        "input": turn_input(wire_text, &images),
                    }),
                    Reply::Send(session),
                )
            }
            Command::Steer { turn, text, images } if self.loaded.contains(&turn.session) => (
                "turn/steer",
                json!({
                    "threadId": turn.session, "expectedTurnId": turn.turn,
                    "input": turn_input(text, &images),
                }),
                Reply::Steer(turn),
            ),
            Command::Compact(session) if self.loaded.contains(&session) => (
                "thread/compact/start",
                json!({"threadId": session}),
                Reply::Compact,
            ),
            Command::RenameSession { session, title } => {
                let name = bounded(title.trim(), 256);
                (
                    "thread/name/set",
                    json!({"threadId": session, "name": name}),
                    Reply::RenameSession(session, name),
                )
            }
            Command::ArchiveSession(session) => (
                "thread/archive",
                json!({"threadId": session}),
                Reply::ArchiveSession(session),
            ),
            Command::ForkSession(session) => (
                "thread/fork",
                json!({
                    "threadId": session, "cwd": root,
                    "approvalPolicy": "on-request", "approvalsReviewer": "user",
                    "sandbox": "workspace-write",
                }),
                Reply::ForkSession,
            ),
            Command::Review { session, target } if self.loaded.contains(&session) => {
                let target = match target {
                    ReviewTarget::UncommittedChanges => json!({"type": "uncommittedChanges"}),
                    ReviewTarget::BaseBranch(branch) => {
                        let branch = branch.trim();
                        if branch.is_empty() {
                            return Err(Failure::Rejected(-32602));
                        }
                        json!({
                            "type": "baseBranch",
                            "branch": bounded(branch, 256),
                        })
                    }
                    ReviewTarget::Custom(instructions) => {
                        let instructions = instructions.trim();
                        if instructions.is_empty() {
                            json!({"type": "uncommittedChanges"})
                        } else {
                            json!({
                                "type": "custom",
                                "instructions": bounded(instructions, MAX_MESSAGE),
                            })
                        }
                    }
                };
                (
                    "review/start",
                    json!({
                        "threadId": session,
                        "delivery": "inline",
                        "target": target,
                    }),
                    Reply::Review(session),
                )
            }
            Command::Stop(turn) if self.loaded.contains(&turn.session) => (
                "turn/interrupt",
                json!({"threadId": turn.session, "turnId": turn.turn}),
                Reply::Stop,
            ),
            Command::Approve { approval, decision } => {
                let pending = self
                    .approvals
                    .get(&approval)
                    .ok_or(Failure::Rejected(-32602))?;
                if Instant::now() >= pending.expires
                    || !pending.decisions.contains(&decision)
                    || decision.grants() && !pending.reviewable
                {
                    return Err(Failure::Rejected(-32602));
                }
                let answer = match pending.kind {
                    ApprovalKind::Command | ApprovalKind::Files => {
                        json!({"decision": decision.wire()})
                    }
                    ApprovalKind::Permissions => {
                        let permissions = if decision.grants() {
                            pending.permissions.clone()
                        } else {
                            json!({})
                        };
                        let scope = if decision == ApprovalDecision::AcceptForSession {
                            "session"
                        } else {
                            "turn"
                        };
                        json!({"permissions": permissions, "scope": scope})
                    }
                };
                return Ok((json!({"id": pending.wire_id, "result": answer}), None));
            }
            _ => return Err(Failure::Rejected(-32602)),
        };
        Ok((request(id, method, params), Some(reply)))
    }

    pub(super) fn reply(
        &mut self,
        id: u64,
        reply: Reply,
        result: &Value,
        root: &Path,
    ) -> Option<Event> {
        Some(match reply {
            Reply::Initialize => return None,
            Reply::Account => Event::Ready {
                login_required: result["requiresOpenaiAuth"] == true && result["account"].is_null(),
            },
            Reply::Session => {
                let session = self.opened(result, root)?;
                Event::SessionOpened(id, session, Vec::new(), None)
            }
            Reply::Recent(session) => {
                let (turns, next) = turns_page(&session.id, result)?;
                Event::SessionOpened(id, session, turns, next)
            }
            Reply::Older(session) => {
                let (turns, next) = turns_page(&session, result)?;
                Event::Older(id, session, turns, next)
            }
            Reply::VerifySession(_) | Reply::Resume | Reply::ForkSession => return None,
            Reply::History => {
                let sessions: Vec<_> = array(&result["data"])
                    .iter()
                    .filter_map(session)
                    .filter(|session| same_root(&session.cwd, root))
                    .collect();
                Event::History(id, sessions, string(&result["nextCursor"]))
            }
            Reply::RateLimits => Event::RateLimits(rate_limits(result)),
            Reply::Models => Event::Models(
                id,
                array(&result["data"]).iter().filter_map(model).collect(),
                string(&result["nextCursor"]),
            ),
            Reply::Skills => Event::Skills(id, skills(result)),
            Reply::Send(session) => {
                let turn = turn(&session, &result["turn"])?;
                Event::TurnStarted(Some(id), turn.key)
            }
            Reply::Steer(turn) => {
                if result["turnId"].as_str() != Some(&turn.turn) {
                    return None;
                }
                Event::Steered(id, turn.session)
            }
            Reply::Stop | Reply::Compact => Event::Acknowledged(id),
            Reply::RenameSession(session, title) => {
                Event::SessionTitle(session, (!title.is_empty()).then_some(title))
            }
            Reply::ArchiveSession(session) => {
                self.loaded.remove(&session);
                Event::SessionArchived(session)
            }
            Reply::Review(session) => {
                if let Some(turn) = turn(&session, &result["turn"]) {
                    Event::TurnStarted(Some(id), turn.key)
                } else {
                    Event::Acknowledged(id)
                }
            }
        })
    }

    pub(super) fn opened(&mut self, result: &Value, root: &Path) -> Option<Session> {
        let mut session = session(&result["thread"])?;
        if !same_root(&session.cwd, root) {
            return None;
        }
        session.model = string(&result["model"]).or(session.model);
        session.effort = string(&result["reasoningEffort"]).or(session.effort);
        self.loaded.insert(session.id.clone());
        Some(session)
    }

    pub(super) fn verify_resume(
        &self,
        id: u64,
        thread: String,
        result: &Value,
        root: &Path,
    ) -> Result<Value, Failure> {
        let current = session(&result["thread"]).ok_or(Failure::Protocol)?;
        if current.id != thread || !same_root(&current.cwd, root) {
            return Err(Failure::Workspace);
        }
        Ok(request(
            id,
            "thread/resume",
            json!({
                "threadId": thread, "cwd": root, "excludeTurns": true,
                "approvalPolicy": "on-request", "approvalsReviewer": "user", "sandbox": "workspace-write",
            }),
        ))
    }

    pub(super) fn notification(&mut self, method: &str, params: &Value, events: &mut Vec<Event>) {
        if method == "serverRequest/resolved" {
            if let Some(id) = self
                .approvals
                .iter()
                .find_map(|(id, pending)| (pending.wire_id == params["requestId"]).then_some(*id))
            {
                self.approvals.remove(&id);
                events.push(Event::ApprovalResolved(id));
            }
            return;
        }
        let Some(session) = params["threadId"].as_str() else {
            return;
        };
        // Notifications may precede a start/resume response. Session IDs are still
        // carried on every event, and the editor only displays its loaded sessions.
        let event = match method {
            "thread/name/updated" => Event::SessionTitle(
                session.to_owned(),
                params["threadName"]
                    .as_str()
                    .map(|name| bounded(name, 1024)),
            ),
            "thread/archived" => {
                self.loaded.remove(session);
                Event::SessionArchived(session.to_owned())
            }
            "thread/compacted" => Event::Item(
                TurnKey {
                    session: session.to_owned(),
                    turn: string(&params["turnId"]).unwrap_or_else(|| "\0compact".into()),
                },
                Item {
                    id: "\0context-compaction".into(),
                    kind: ItemKind::Compaction,
                    text: String::new(),
                    output: String::new(),
                    status: "completed".into(),
                    files: Vec::new(),
                    file_stats: Vec::new(),
                },
                true,
            ),
            "turn/started" | "turn/completed" => {
                let Some(turn) = turn(session, &params["turn"]) else {
                    return;
                };
                if method == "turn/started" {
                    Event::TurnStarted(None, turn.key)
                } else {
                    self.commentary.retain(|(key, _)| key != &turn.key);
                    self.file_reviews.retain(|(key, _), _| key != &turn.key);
                    self.approvals.retain(|id, pending| {
                        if pending.turn == turn.key {
                            events.push(Event::ApprovalResolved(*id));
                            false
                        } else {
                            true
                        }
                    });
                    if let Some(message) = params["turn"]["error"]["message"].as_str() {
                        events.push(Event::Item(
                            turn.key.clone(),
                            Item {
                                id: "\0turn-error".into(),
                                kind: ItemKind::Error,
                                text: bounded(message, MAX_OUTPUT),
                                output: String::new(),
                                status: "failed".into(),
                                files: Vec::new(),
                                file_stats: Vec::new(),
                            },
                            true,
                        ));
                    }
                    Event::TurnEnded(turn.key, turn.status)
                }
            }
            "item/started" | "item/completed" => {
                let Some(key) = key(params) else {
                    return;
                };
                let value = &params["item"];
                let Some(mut item) = item(value) else {
                    return;
                };
                if item.kind == ItemKind::Commentary {
                    self.commentary.insert((key.clone(), item.id.clone()));
                } else if item.kind == ItemKind::Message
                    && self.commentary.contains(&(key.clone(), item.id.clone()))
                {
                    item.kind = ItemKind::Commentary;
                }
                if method == "item/started" && item.kind == ItemKind::FileChange {
                    self.remember_file_review(
                        &key,
                        &item.id,
                        &params["item"]["changes"],
                        &item.output,
                        events,
                    );
                }
                Event::Item(key, item, method == "item/completed")
            }
            "item/fileChange/patchUpdated" => {
                let (Some(key), Some(id)) = (key(params), string(&params["itemId"])) else {
                    return;
                };
                let (files, patch, _) = changes(&params["changes"]);
                self.remember_file_review(&key, &id, &params["changes"], &patch, events);
                Event::Files(key, id, files, patch)
            }
            "turn/plan/updated" => {
                let Some(turn) = key(params) else { return };
                let mut text = bounded(
                    params["explanation"].as_str().unwrap_or_default(),
                    MAX_OUTPUT,
                );
                for step in array(&params["plan"]) {
                    let marker = match step["status"].as_str() {
                        Some("completed") => "✓ ",
                        Some("inProgress") => "▸ ",
                        _ => "○ ",
                    };
                    if let Some(step) = step["step"].as_str() {
                        if !text.is_empty() {
                            append(&mut text, "\n", MAX_OUTPUT);
                        }
                        append(&mut text, marker, MAX_OUTPUT);
                        append(&mut text, step, MAX_OUTPUT);
                    }
                }
                Event::Item(
                    turn,
                    Item {
                        id: "\0turn-plan".into(),
                        kind: ItemKind::Plan,
                        text,
                        output: String::new(),
                        status: String::new(),
                        files: Vec::new(),
                        file_stats: Vec::new(),
                    },
                    false,
                )
            }
            "item/mcpToolCall/progress" => {
                let (Some(turn), Some(id), Some(message)) = (
                    key(params),
                    string(&params["itemId"]),
                    params["message"].as_str(),
                ) else {
                    return;
                };
                let mut output = bounded(message, MAX_OUTPUT);
                append(&mut output, "\n", MAX_OUTPUT);
                Event::Delta(turn, id, DeltaKind::Output, output)
            }
            "item/plan/delta" => {
                let (Some(turn), Some(id), Some(delta)) = (
                    key(params),
                    string(&params["itemId"]),
                    params["delta"].as_str(),
                ) else {
                    return;
                };
                Event::Delta(turn, id, DeltaKind::Plan, bounded(delta, MAX_MESSAGE))
            }
            "item/agentMessage/delta"
            | "item/commandExecution/outputDelta"
            | "item/fileChange/outputDelta" => {
                let (Some(key), Some(id), Some(delta)) = (
                    key(params),
                    string(&params["itemId"]),
                    params["delta"].as_str(),
                ) else {
                    return;
                };
                let (kind, limit) = if method == "item/agentMessage/delta" {
                    let kind = if self.commentary.contains(&(key.clone(), id.clone())) {
                        DeltaKind::Commentary
                    } else {
                        DeltaKind::Message
                    };
                    (kind, MAX_MESSAGE)
                } else {
                    (DeltaKind::Output, MAX_OUTPUT)
                };
                if let Some(Event::Delta(previous, item, target, text)) = events.last_mut()
                    && *previous == key
                    && *item == id
                    && *target == kind
                    && text.len() + delta.len() <= limit
                {
                    text.push_str(delta);
                    return;
                }
                Event::Delta(key, id, kind, bounded(delta, limit))
            }
            "account/rateLimits/updated" => Event::RateLimits(rate_limits(params)),
            "thread/tokenUsage/updated" => {
                let Some(key) = key(params) else { return };
                let usage = &params["tokenUsage"];
                Event::Tokens(
                    key,
                    usage["total"]["totalTokens"].as_u64().unwrap_or_default(),
                    usage["last"]["totalTokens"].as_u64().unwrap_or_default(),
                    usage["modelContextWindow"].as_u64(),
                )
            }
            _ => return,
        };
        events.push(event);
    }

    fn remember_file_review(
        &mut self,
        turn: &TurnKey,
        item: &str,
        changes: &Value,
        patch: &str,
        events: &mut Vec<Event>,
    ) {
        let file_updates = array(changes);
        let complete = !file_updates.is_empty()
            && file_updates.len() <= MAX_FILES
            && file_bytes(file_updates).is_some_and(|bytes| bytes <= MAX_OUTPUT)
            && !patch.trim().is_empty();
        let key = (turn.clone(), item.to_owned());
        if !complete {
            self.file_reviews.remove(&key);
        } else if self.file_reviews.len() < 256 || self.file_reviews.contains_key(&key) {
            self.file_reviews.insert(key, patch.to_owned());
        }
        for (&id, pending) in &mut self.approvals {
            let Some((target, root, reason)) = &pending.file else {
                continue;
            };
            if pending.turn != *turn || *target != item {
                continue;
            }
            let (details, reviewable) = file_approval(root, reason, complete.then_some(patch));
            pending.reviewable = reviewable;
            events.push(Event::Approval(Approval {
                id,
                turn: turn.clone(),
                item: item.to_owned(),
                kind: ApprovalKind::Files,
                details,
                reviewable,
                decisions: pending.decisions.clone(),
            }));
        }
    }

    pub(super) fn server_request(
        &mut self,
        local_id: u64,
        id: Value,
        method: &str,
        params: &Value,
        events: &mut Vec<Event>,
    ) -> Option<Value> {
        let kind = match method {
            "item/commandExecution/requestApproval" => ApprovalKind::Command,
            "item/fileChange/requestApproval" => ApprovalKind::Files,
            "item/permissions/requestApproval" => ApprovalKind::Permissions,
            _ => {
                return Some(
                    json!({"id": id, "error": {"code": -32601, "message": "Request unsupported by Winc"}}),
                );
            }
        };
        let (Some(turn), Some(item)) = (key(params), string(&params["itemId"])) else {
            return Some(
                json!({"id": id, "error": {"code": -32602, "message": "Invalid approval request"}}),
            );
        };
        if !self.loaded.contains(&turn.session) || self.approvals.len() >= 64 {
            return Some(
                json!({"id": id, "error": {"code": -32000, "message": "Approval unavailable"}}),
            );
        }
        let permission = &params["permissions"];
        let (details, reviewable) = match kind {
            ApprovalKind::Command => {
                let display = json!({
                    "command": params["command"],
                    "kind": params["kind"],
                    "cwd": params["cwd"],
                    "networkApprovalContext": params["networkApprovalContext"],
                    "reason": params["reason"],
                    "additionalPermissions": params["additionalPermissions"],
                });
                let reviewable =
                    params["command"].is_string() || params["networkApprovalContext"].is_object();
                (
                    serde_json::to_string_pretty(&display).unwrap_or_default(),
                    reviewable,
                )
            }
            ApprovalKind::Files => {
                let patch = self.file_reviews.get(&(turn.clone(), item.clone()));
                let grant_root = params["grantRoot"].as_str().unwrap_or_default();
                let reason = params["reason"].as_str().unwrap_or_default();
                file_approval(grant_root, reason, patch.map(String::as_str))
            }
            ApprovalKind::Permissions => (
                serde_json::to_string_pretty(permission).unwrap_or_default(),
                permission.is_object(),
            ),
        };
        let reviewable = reviewable && details.len() <= MAX_REVIEW;
        use ApprovalDecision::{Accept, AcceptForSession, Cancel, Decline};
        let decisions = match (kind, params["availableDecisions"].as_array()) {
            (ApprovalKind::Command, Some(values)) => values
                .iter()
                .filter_map(|value| {
                    [Accept, AcceptForSession, Decline, Cancel]
                        .into_iter()
                        .find(|decision| value.as_str() == Some(decision.wire()))
                })
                .collect::<Vec<_>>(),
            (ApprovalKind::Permissions, _) => vec![Accept, AcceptForSession, Decline],
            _ => vec![Accept, AcceptForSession, Decline, Cancel],
        };
        if decisions.is_empty()
            || !reviewable && !decisions.iter().any(|decision| !decision.grants())
        {
            return Some(
                json!({"id": id, "error": {"code": -32602, "message": "Approval cannot be reviewed"}}),
            );
        }
        self.approvals.insert(
            local_id,
            PendingApproval {
                wire_id: id,
                expires: Instant::now() + APPROVAL_TIMEOUT,
                turn: turn.clone(),
                kind,
                permissions: permission.clone(),
                reviewable,
                decisions: decisions.clone(),
                file: if kind == ApprovalKind::Files {
                    let root = params["grantRoot"].as_str().unwrap_or_default();
                    let reason = params["reason"].as_str().unwrap_or_default();
                    (root.len().saturating_add(reason.len()).saturating_add(2) <= MAX_REVIEW)
                        .then(|| (item.clone(), root.to_owned(), reason.to_owned()))
                } else {
                    None
                },
            },
        );
        events.push(Event::Approval(Approval {
            id: local_id,
            turn,
            item,
            kind,
            details: bounded(&details, MAX_REVIEW),
            reviewable,
            decisions,
        }));
        None
    }

    pub(super) fn expire_approvals(&mut self, now: Instant, events: &mut Vec<Event>) -> Vec<Value> {
        let mut replies = Vec::new();
        self.approvals.retain(|id, pending| {
            if now < pending.expires {
                return true;
            }
            replies.push(json!({
                "id": pending.wire_id,
                "error": {"code": -32000, "message": "Winc approval expired"},
            }));
            events.push(Event::ApprovalExpired(*id));
            false
        });
        replies
    }

    pub(super) fn remove_approval(&mut self, id: u64) {
        self.approvals.remove(&id);
    }
}

fn file_bytes(changes: &[Value]) -> Option<usize> {
    changes.iter().try_fold(0usize, |total, change| {
        let path = change["path"].as_str()?;
        let diff = change["diff"].as_str()?;
        Some(
            total
                .saturating_add(path.len())
                .saturating_add(diff.len())
                .saturating_add(2),
        )
    })
}

fn file_approval(root: &str, reason: &str, patch: Option<&str>) -> (String, bool) {
    let details = format!("{root}\n{reason}\n{}", patch.unwrap_or_default());
    let complete = patch.is_some() || !root.is_empty();
    let reviewable = complete && details.len() <= MAX_REVIEW;
    (bounded(&details, MAX_REVIEW), reviewable)
}

fn same_root(a: &Path, b: &Path) -> bool {
    a == b || (cfg!(windows) && winc_config::files::canonicalize(a).is_ok_and(|real| real == b))
}

pub(super) fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"id": id, "method": method, "params": params})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_commentary_in_live_messages_and_history() {
        let mut protocol = Protocol::default();
        let mut events = Vec::new();
        for (id, phase) in [("progress", "commentary"), ("answer", "final_answer")] {
            let message = json!({
                "type": "agentMessage", "id": id, "phase": phase, "text": id
            });
            let params = json!({"threadId": "s", "turnId": "t", "item": message});
            protocol.notification("item/started", &params, &mut events);
            protocol.notification(
                "item/agentMessage/delta",
                &json!({"threadId": "s", "turnId": "t", "itemId": id, "delta": id}),
                &mut events,
            );
            protocol.notification("item/completed", &params, &mut events);
            assert_eq!(
                item(&message).unwrap().kind,
                if id == "answer" {
                    ItemKind::Message
                } else {
                    ItemKind::Commentary
                }
            );
        }
        assert!(matches!(
            events.as_slice(),
            [Event::Item(_, started, false), Event::Delta(_, _, DeltaKind::Commentary, _),
             Event::Item(_, completed, true), Event::Item(_, answer, false),
             Event::Delta(_, _, DeltaKind::Message, _), Event::Item(_, _, true)]
                if started.kind == ItemKind::Commentary && completed.kind == ItemKind::Commentary
                    && answer.kind == ItemKind::Message
        ));
    }

    #[test]
    fn reads_codex_quota_windows_and_converts_usage_to_remaining() {
        let limits = rate_limits(&json!({"rateLimitsByLimitId": {"codex": {
            "primary": {"usedPercent": 60.5, "windowDurationMins": 300, "resetsAt": 12345},
            "secondary": {"usedPercent": 12, "windowDurationMins": 10080}
        }}}));
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0].remaining, 39.5);
        assert_eq!(limits[0].minutes, 300);
        assert_eq!(limits[0].resets_at, Some(12345));
        assert_eq!(limits[1].remaining, 88.0);
        assert!(rate_limits(&json!({"rateLimits": null})).is_empty());
    }

    #[test]
    fn turn_start_applies_the_selected_permissions() {
        use crate::PermissionMode;

        let mut protocol = Protocol::default();
        protocol.loaded.insert("thread".into());
        for (permissions, approval, reviewer, sandbox) in [
            (PermissionMode::Ask, "on-request", "user", "workspaceWrite"),
            (
                PermissionMode::AutoReview,
                "on-request",
                "auto_review",
                "workspaceWrite",
            ),
            (
                PermissionMode::FullAccess,
                "never",
                "user",
                "dangerFullAccess",
            ),
        ] {
            let (request, _) = protocol
                .command(
                    1,
                    Command::Send {
                        session: "thread".into(),
                        text: "Hello".into(),
                        images: Vec::new(),
                        model: None,
                        effort: None,
                        permissions,
                        plan_mode: false,
                    },
                    Path::new("/workspace"),
                )
                .unwrap();
            let params = &request["params"];
            assert_eq!(params["approvalPolicy"], approval);
            assert_eq!(params["approvalsReviewer"], reviewer);
            assert_eq!(params["sandboxPolicy"]["type"], sandbox);
            if sandbox == "workspaceWrite" {
                assert_eq!(params["sandboxPolicy"]["networkAccess"], false);
            }
        }
    }

    #[test]
    fn expired_approvals_invalidate_the_original_wire_request() {
        let mut protocol = Protocol::default();
        protocol.loaded.insert("thread".into());
        let mut events = Vec::new();
        let params = json!({
            "threadId": "thread", "turnId": "turn", "itemId": "command", "command": "echo example",
        });
        assert!(
            protocol
                .server_request(
                    1,
                    json!("server-id"),
                    "item/commandExecution/requestApproval",
                    &params,
                    &mut events,
                )
                .is_none()
        );
        let replies = protocol.expire_approvals(Instant::now() + APPROVAL_TIMEOUT, &mut events);
        assert_eq!(replies[0]["id"], "server-id");
        assert!(replies[0].get("result").is_none());
        assert!(matches!(events.last(), Some(Event::ApprovalExpired(1))));
        assert!(
            protocol
                .command(
                    2,
                    Command::Approve {
                        approval: 1,
                        decision: ApprovalDecision::Accept,
                    },
                    Path::new("/project")
                )
                .is_err()
        );
    }

    #[test]
    fn failed_turn_keeps_the_diagnostic_and_resolves_pending_review() {
        let mut protocol = Protocol::default();
        protocol.loaded.insert("thread".into());
        let mut events = Vec::new();
        let approval = json!({
            "threadId": "thread", "turnId": "turn", "itemId": "command", "command": "echo example",
        });
        protocol.server_request(
            1,
            json!(7),
            "item/commandExecution/requestApproval",
            &approval,
            &mut events,
        );
        events.clear();
        protocol.notification("turn/completed", &json!({
            "threadId": "thread",
            "turn": {"id":"turn", "status":"failed", "error":{"message":"tool connection lost"}, "items":[]},
        }), &mut events);
        assert!(matches!(events.as_slice(), [
            Event::ApprovalResolved(1),
            Event::Item(_, item, true),
            Event::TurnEnded(_, TurnStatus::Failed),
        ] if item.kind == ItemKind::Error && item.text == "tool connection lost"));
    }

    #[test]
    fn line_counts_read_the_agent_patch_and_ignore_its_headers() {
        let change = json!({
            "path": "src/lib.rs", "kind": {"type": "update"},
            "diff": "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,2 +1,3 @@\n-old\n+new\n+++ prefix\n context\n\nMoved to: src/main.rs",
        });
        assert_eq!(
            line_changes(&change),
            Some(LineChanges {
                added: 2,
                removed: 1
            })
        );
        let change = json!({"path":"new.txt","kind":{"type":"add"},"diff":"one\ntwo\n"});
        assert_eq!(
            line_changes(&change),
            Some(LineChanges {
                added: 2,
                removed: 0
            })
        );
    }

    #[test]
    fn turn_input_includes_png_as_an_image() {
        let img1: std::sync::Arc<[u8]> = std::sync::Arc::from(&[0x89, b'P', b'N', b'G'][..]);
        let img2: std::sync::Arc<[u8]> = std::sync::Arc::from(&[0_u8][..]);
        let input = turn_input("Describe this".into(), &[img1, img2.clone()]);
        assert_eq!(input[0]["text"], "Describe this");
        assert_eq!(input[1]["type"], "image");
        assert_eq!(input[1]["url"], "data:image/png;base64,iVBORw==");
        assert_eq!(input[2]["type"], "image");
        assert_eq!(turn_input(String::new(), &[img2]).len(), 1);
    }

    #[test]
    fn p0_codex_commands_encode_plan_compact_review_rename_archive_and_fork() {
        let mut protocol = Protocol::default();
        let root = Path::new("/project");
        protocol.loaded.insert("t1".into());

        // Plan mode forces readOnly sandbox and prefixes plan instruction even for empty text.
        let (req, _) = protocol
            .command(
                1,
                Command::Send {
                    session: "t1".into(),
                    text: String::new(),
                    images: Vec::new(),
                    model: None,
                    effort: None,
                    permissions: PermissionMode::FullAccess,
                    plan_mode: true,
                },
                root,
            )
            .unwrap();
        assert_eq!(req["params"]["sandboxPolicy"]["type"], "readOnly");
        assert!(
            req["params"]["input"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Plan mode")
        );

        let (req, reply) = protocol.command(2, Command::Compact("t1".into()), root).unwrap();
        assert_eq!(req["method"], "thread/compact/start");
        assert!(matches!(
            protocol.reply(2, reply.unwrap(), &json!({}), root),
            Some(Event::Acknowledged(2))
        ));

        let (req, reply) = protocol
            .command(
                3,
                Command::RenameSession {
                    session: "t1".into(),
                    title: "Renamed".into(),
                },
                root,
            )
            .unwrap();
        assert_eq!(req["method"], "thread/name/set");
        assert_eq!(req["params"]["name"], "Renamed");
        assert!(matches!(
            protocol.reply(3, reply.unwrap(), &json!({}), root),
            Some(Event::SessionTitle(s, Some(t))) if s == "t1" && t == "Renamed"
        ));

        let (req, reply) = protocol
            .command(
                4,
                Command::Review {
                    session: "t1".into(),
                    target: ReviewTarget::UncommittedChanges,
                },
                root,
            )
            .unwrap();
        assert_eq!(req["method"], "review/start");
        assert_eq!(req["params"]["target"]["type"], "uncommittedChanges");
        assert!(matches!(
            protocol.reply(4, reply.unwrap(), &json!({}), root),
            Some(Event::Acknowledged(4))
        ));

        let (req, _) = protocol
            .command(
                7,
                Command::Review {
                    session: "t1".into(),
                    target: ReviewTarget::BaseBranch("main".into()),
                },
                root,
            )
            .unwrap();
        assert_eq!(req["params"]["target"]["type"], "baseBranch");
        assert_eq!(req["params"]["target"]["branch"], "main");

        let (req, _) = protocol
            .command(
                8,
                Command::Review {
                    session: "t1".into(),
                    target: ReviewTarget::Custom("Focus on safety".into()),
                },
                root,
            )
            .unwrap();
        assert_eq!(req["params"]["target"]["type"], "custom");
        assert_eq!(req["params"]["target"]["instructions"], "Focus on safety");

        assert!(
            protocol
                .command(
                    9,
                    Command::Review {
                        session: "t1".into(),
                        target: ReviewTarget::BaseBranch("  ".into()),
                    },
                    root,
                )
                .is_err()
        );

        let (req, _) = protocol.command(5, Command::ForkSession("t1".into()), root).unwrap();
        assert_eq!(req["method"], "thread/fork");

        let (req, reply) = protocol.command(6, Command::ArchiveSession("t1".into()), root).unwrap();
        assert_eq!(req["method"], "thread/archive");
        assert!(matches!(
            protocol.reply(6, reply.unwrap(), &json!({}), root),
            Some(Event::SessionArchived(s)) if s == "t1"
        ));
        assert!(!protocol.loaded.contains("t1"));
    }

    #[test]
    fn parses_review_mode_and_compaction_items_and_notifications() {
        let mut protocol = Protocol::default();
        let mut events = Vec::new();
        protocol.notification(
            "item/started",
            &json!({
                "threadId": "t1",
                "turnId": "turn-1",
                "item": {"id": "rev-1", "type": "enteredReviewMode", "review": "current changes"}
            }),
            &mut events,
        );
        protocol.notification(
            "item/completed",
            &json!({
                "threadId": "t1",
                "turnId": "turn-1",
                "item": {"id": "rev-2", "type": "exitedReviewMode", "review": "### Findings\nNo bugs."}
            }),
            &mut events,
        );
        protocol.notification(
            "item/completed",
            &json!({
                "threadId": "t1",
                "turnId": "turn-1",
                "item": {"id": "cmp-1", "type": "contextCompaction", "status": "completed"}
            }),
            &mut events,
        );
        protocol.notification(
            "thread/compacted",
            &json!({"threadId": "t1", "turnId": "turn-2"}),
            &mut events,
        );
        assert!(matches!(
            events.as_slice(),
            [
                Event::Item(_, entered, false),
                Event::Item(_, exited, true),
                Event::Item(_, compacted_item, true),
                Event::Item(compacted_turn, compacted_notif, true),
            ]
                if entered.kind == ItemKind::Commentary
                    && entered.text == "current changes"
                    && exited.kind == ItemKind::Message
                    && exited.text.contains("No bugs.")
                    && compacted_item.kind == ItemKind::Compaction
                    && compacted_notif.kind == ItemKind::Compaction
                    && compacted_turn.turn == "turn-2"
        ));
    }

    #[test]
    fn skills_list_request_and_response_parse_nested_and_flat_entries() {
        let mut protocol = Protocol::default();
        let root = Path::new("/project");
        let (req, reply) = protocol.command(7, Command::Skills, root).unwrap();
        assert_eq!(req["method"], "skills/list");
        assert_eq!(req["params"]["cwds"][0], "/project");
        assert!(matches!(reply, Some(Reply::Skills)));

        let nested = json!({
            "data": [{
                "cwd": "/project",
                "skills": [
                    {"name": "code-review", "shortDescription": "Review changes", "enabled": true},
                    {"name": "disabled-skill", "description": "Skip me", "enabled": false},
                    {"name": "CODE-REVIEW", "description": "Duplicate ignored"}
                ]
            }],
            "skills": [
                {"name": "$refactor", "description": "Refactor module"}
            ]
        });
        let Some(Event::Skills(7, list)) = protocol.reply(7, Reply::Skills, &nested, root) else {
            panic!("expected Skills event");
        };
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "code-review");
        assert_eq!(list[0].description, "Review changes");
        assert_eq!(list[1].name, "refactor");
        assert_eq!(list[1].description, "Refactor module");
    }
}
