use std::collections::BTreeMap;

use super::{AgentPreferences, Json, WindowFrame};

/// Window panes and JSON settings recovered from `state.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionPanes {
    /// 窗格的排列，叶子是 `panes` 中的序号。
    pub tree: PaneNode,
    /// 各窗格的标签。
    pub panes: Vec<SessionPane>,
    /// 前台的窗格（`panes` 中的序号）。
    pub focused: usize,
}

/// 窗格排列的节点。
#[derive(Debug, Clone, PartialEq)]
pub enum PaneNode {
    /// 一个窗格（`SessionPanes::panes` 中的序号）。
    Pane(usize),
    /// 拆成两半：`column` 为真时上下排，`share` 是前一半所占的比例。
    Split {
        /// 是否上下排。
        column: bool,
        /// 前一半所占的比例。
        share: f32,
        /// 前一半。
        first: Box<PaneNode>,
        /// 后一半。
        second: Box<PaneNode>,
    },
}

/// 一个窗格的标签：`Session::tabs` 中的序号，以及其中的当前标签。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SessionPane {
    /// 标签，按标签栏中的顺序。
    pub tabs: Vec<usize>,
    /// 当前标签。
    pub active: Option<usize>,
}

/// 读取 `"panes"`：格式不对时返回 `None`，只是不恢复拆分。
pub(super) fn read_panes(value: &Json) -> Option<SessionPanes> {
    let object = value.as_object()?;
    let index = |v: &Json| {
        v.as_number()
            .filter(|n| n.is_finite() && *n >= 0.0)
            .map(|n| n as usize)
    };
    let panes = (object.get("panes")?.as_array()?.iter())
        .map(|pane| {
            let pane = pane.as_object()?;
            let tabs = pane
                .get("tabs")?
                .as_array()?
                .iter()
                .filter_map(index)
                .collect();
            Some(SessionPane {
                tabs,
                active: pane.get("active").and_then(index),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let tree = read_node(object.get("tree")?, 0)?;
    let focused = object.get("focused").and_then(index).unwrap_or(0);
    Some(SessionPanes {
        tree,
        panes,
        focused,
    })
}

/// 读取窗格排列的一个节点；嵌套过深时放弃。
pub(super) fn read_node(value: &Json, depth: usize) -> Option<PaneNode> {
    if depth > 32 {
        return None;
    }
    let object = value.as_object()?;
    if let Some(pane) = object.get("pane") {
        let at = pane.as_number().filter(|n| n.is_finite() && *n >= 0.0)?;
        return Some(PaneNode::Pane(at as usize));
    }
    let share = object.get("share")?.as_number()?.clamp(0.05, 0.95) as f32;
    Some(PaneNode::Split {
        column: object.get("split")?.as_str()? == "column",
        share,
        first: Box::new(read_node(object.get("first")?, depth + 1)?),
        second: Box::new(read_node(object.get("second")?, depth + 1)?),
    })
}

/// 返回写进 `state.json` 的窗格，格式见 [`read_panes`]。
pub(super) fn panes_json(panes: &SessionPanes) -> Json {
    let pane = |p: &SessionPane| {
        let tabs = p.tabs.iter().map(|&t| Json::Number(t as f64)).collect();
        let mut items = vec![("tabs", Json::Array(tabs))];
        if let Some(active) = p.active {
            items.push(("active", Json::Number(active as f64)));
        }
        Json::object(items)
    };
    Json::object(vec![
        ("tree", node_json(&panes.tree)),
        ("panes", Json::Array(panes.panes.iter().map(pane).collect())),
        ("focused", Json::Number(panes.focused as f64)),
    ])
}

pub(super) fn node_json(node: &PaneNode) -> Json {
    match node {
        PaneNode::Pane(at) => Json::object(vec![("pane", Json::Number(*at as f64))]),
        PaneNode::Split {
            column,
            share,
            first,
            second,
        } => Json::object(vec![
            (
                "split",
                Json::String(if *column { "column" } else { "row" }.into()),
            ),
            ("share", Json::Number(f64::from(*share))),
            ("first", node_json(first)),
            ("second", node_json(second)),
        ]),
    }
}

/// 返回写进 `state.json` 的窗口大小和位置，格式见 [`window_frame`]。
pub(super) fn window_json(frame: &WindowFrame) -> Json {
    let mut window = vec![
        ("width", Json::Number(frame.width)),
        ("height", Json::Number(frame.height)),
        ("scale", Json::Number(frame.scale)),
        ("maximized", Json::Bool(frame.maximized)),
    ];
    if let Some((x, y)) = frame.position {
        window.push(("x", Json::Number(x)));
        window.push(("y", Json::Number(y)));
    }
    Json::object(window)
}

/// 从 `state.json` 的 `agentPreferences` 一节读出各 Agent 保存的授权方式、模型与推理强度。
pub(super) fn agent_preferences(json: Option<&Json>) -> BTreeMap<String, AgentPreferences> {
    let Some(entries) = json.and_then(Json::as_object) else {
        return BTreeMap::new();
    };
    let text = |obj: &BTreeMap<String, Json>, key: &str| {
        obj.get(key)
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    entries
        .iter()
        .filter(|(agent, _)| !agent.is_empty())
        .filter_map(|(agent, value)| {
            let obj = value.as_object()?;
            let prefs = AgentPreferences {
                mode: text(obj, "mode"),
                model: text(obj, "model"),
                effort: text(obj, "effort"),
            };
            (!prefs.is_empty()).then(|| (agent.clone(), prefs))
        })
        .collect()
}

/// 返回写进 `state.json` 的各 Agent 偏好；全部为空时返回 `None`。
pub(super) fn agent_preferences_json(
    preferences: &BTreeMap<String, AgentPreferences>,
) -> Option<Json> {
    let entries: Vec<(String, Json)> = preferences
        .iter()
        .filter(|(agent, prefs)| !agent.is_empty() && !prefs.is_empty())
        .filter_map(|(agent, prefs)| {
            let mut items = Vec::new();
            if let Some(mode) = prefs.mode.as_deref().filter(|s| !s.is_empty()) {
                items.push(("mode", Json::String(mode.to_owned())));
            }
            if let Some(model) = prefs.model.as_deref().filter(|s| !s.is_empty()) {
                items.push(("model", Json::String(model.to_owned())));
            }
            if let Some(effort) = prefs.effort.as_deref().filter(|s| !s.is_empty()) {
                items.push(("effort", Json::String(effort.to_owned())));
            }
            (!items.is_empty()).then(|| (agent.clone(), Json::object(items)))
        })
        .collect();
    (!entries.is_empty()).then(|| Json::Object(entries.into_iter().collect()))
}

/// 从 `state.json` 的 `window` 一节读出窗口的大小和位置；缺项或者数值不合理时为 `None`。
/// 读取 `previewMode`：对象按种类取各自的方式，字符串用于全部种类。
pub(super) fn preview_modes(json: Option<&Json>) -> BTreeMap<String, String> {
    const KINDS: [&str; 3] = ["markdown", "svg", "table"];
    let valid = |mode: &&str| matches!(*mode, "split" | "preview");
    match json {
        Some(Json::Object(modes)) => (modes.iter())
            .filter(|(kind, _)| KINDS.contains(&kind.as_str()))
            .filter_map(|(kind, mode)| {
                Some((kind.clone(), mode.as_str().filter(valid)?.to_owned()))
            })
            .collect(),
        Some(Json::String(mode)) if valid(&mode.as_str()) => {
            KINDS.map(|kind| (kind.to_owned(), mode.clone())).into()
        }
        _ => BTreeMap::new(),
    }
}

pub(super) fn window_frame(json: &std::collections::BTreeMap<String, Json>) -> Option<WindowFrame> {
    let number = |key: &str| json.get(key).and_then(Json::as_number);
    let (width, height, scale) = (number("width")?, number("height")?, number("scale")?);
    (width > 0.0 && height > 0.0 && scale > 0.0).then_some(WindowFrame {
        position: number("x").zip(number("y")),
        width,
        height,
        scale,
        maximized: json
            .get("maximized")
            .and_then(Json::as_bool)
            .unwrap_or(false),
    })
}
