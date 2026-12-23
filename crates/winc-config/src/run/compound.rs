//! 同一个运行配置文件中的依赖关系。解析结束后统一检查，允许引用写在后面的配置。

use std::collections::HashMap;

use winc_i18n::t;

use super::{Json, Problems, RunConfig, text};

/// 项目中的一个运行任务。纯组合任务的命令为空，不单独启动终端。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunTask {
    /// 依赖全部成功后运行的命令。
    pub config: RunConfig,
    /// 同一个文件中依赖的配置名。
    pub depends_on: Vec<String>,
    /// 依赖项是否按列出的顺序逐一运行。
    pub sequence: bool,
}

pub(super) fn dependencies(item: &Json, problems: &mut Problems) -> Option<(Vec<String>, bool)> {
    let sequence = match item.get("dependsOrder") {
        None => false,
        Some(value) => match value.as_str() {
            Some("parallel") => false,
            Some("sequence") => true,
            _ => {
                problems
                    .key("dependsOrder")
                    .push(t!("config-run-order-invalid").to_owned());
                return None;
            }
        },
    };
    let Some(value) = item.get("dependsOn") else {
        return Some((Vec::new(), sequence));
    };
    let problems = &mut problems.key("dependsOn");
    let values = match value {
        Json::String(_) => {
            let name = text(value).filter(|s| !s.trim().is_empty());
            if name.is_none() {
                problems.push(t!("config-run-required", name = "dependsOn"));
            }
            return Some((vec![name?], sequence));
        }
        Json::Array(values) => values.as_slice(),
        _ => {
            problems.push(t!("config-run-dependency-invalid").to_owned());
            return None;
        }
    };
    let mut names = Vec::new();
    for (index, value) in values.iter().enumerate() {
        let Some(name) = text(value).filter(|s| !s.trim().is_empty()) else {
            problems
                .index(index)
                .push(t!("config-run-required", name = "dependsOn"));
            return None;
        };
        names.push(name);
    }
    Some((names, sequence))
}

/// 用显式栈检查依赖，避免长链耗尽调用栈。无效配置及其调用者不进入运行菜单。
pub(super) fn validate(
    tasks: &mut Vec<RunTask>,
    positions: &[usize],
    items: &[Json],
    problems: &mut Problems,
) {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Unseen,
        Visiting,
        Valid,
        Invalid,
    }
    let indices: HashMap<_, _> = tasks
        .iter()
        .enumerate()
        .map(|(i, t)| (t.config.name.as_str(), i))
        .collect();
    let mut state = vec![State::Unseen; tasks.len()];
    let mut stack = Vec::new();
    for root in 0..tasks.len() {
        if state[root] != State::Unseen {
            continue;
        }
        stack.push((root, 0));
        while let Some((i, next)) = stack.pop() {
            state[i] = State::Visiting;
            let Some(name) = tasks[i].depends_on.get(next) else {
                state[i] = State::Valid;
                continue;
            };
            let message = match indices.get(name.as_str()).copied() {
                Some(j) if state[j] == State::Unseen => {
                    stack.push((i, next));
                    stack.push((j, 0));
                    continue;
                }
                Some(j) if state[j] == State::Valid => {
                    stack.push((i, next + 1));
                    continue;
                }
                Some(j) if state[j] == State::Visiting => {
                    t!("config-run-dependency-cycle", name = name.as_str())
                }
                _ => t!("config-run-dependency-missing", name = name.as_str()),
            };
            state[i] = State::Invalid;
            let index = positions[i];
            let entry = &mut problems.index(index);
            let field = &mut entry.key("dependsOn");
            if matches!(items[index].get("dependsOn"), Some(Json::Array(_))) {
                field.index(next).with_value(message);
            } else {
                field.with_value(message);
            }
        }
    }
    let mut valid = state.into_iter();
    tasks.retain(|_| valid.next() == Some(State::Valid));
}
