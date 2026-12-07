//! 插件界面条目、命令与对话框行的显示条件。

use std::collections::BTreeMap;

use super::inputs::Input;
use super::keys::{ROW_WHEN_FIELDS, WHEN_FIELDS};
use super::platforms::{Platform, Platforms};
use super::settings::{Setting, SettingType};
use super::{Json, relative_path, strings, valid_extension, valid_language_id};

#[cfg(test)]
mod tests;

/// `projectFiles` 中一个路径最多包含的段数。
pub const MAX_PROJECT_FILE_SEGMENTS: usize = 8;

/// 插件界面条目与快捷键的生效条件及保存时运行命令的条件。
///
/// 各字段同时成立时条件成立，一个字段中的多个取值满足其一即可。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct When {
    /// 目标语言标识。
    pub languages: Option<Vec<String>>,
    /// 目标文件扩展名。
    pub extensions: Option<Vec<String>>,
    /// 目标文件名。
    pub file_names: Option<Vec<String>>,
    /// 项目目录下的路径，各段可以用 `*` 匹配段内任意文字。
    pub project_files: Option<Vec<String>>,
    /// 项目所在 Git 仓库远程地址的主机：主机模式，或 `${setting:<id>}` 引用的本插件字符串设置。
    pub git_hosts: Option<Vec<String>>,
    /// 本插件设置的键与可取的值，当前值等于其中之一时成立。
    pub settings: Option<BTreeMap<String, Vec<Json>>>,
    /// 同一对话框中设置或输入的键与可取的值，按对话框中当前显示的值判断。
    pub values: Option<BTreeMap<String, Vec<Json>>>,
    /// 为 `true` 时只在远端项目中成立，为 `false` 时只在本机项目或没有项目时成立。
    pub remote: Option<bool>,
    /// 运行命令的主机的系统须在其中，不要求包含在插件声明的系统之内。
    pub platforms: Option<Platforms>,
}

// 条件中的数值均为有限数，比较满足自反性。
impl Eq for When {}

impl When {
    /// 判断两组条件是否因文件属性、设置、远端状态或平台而互斥。
    pub fn excludes(&self, other: &Self) -> bool {
        let disjoint = |left: &Option<Vec<String>>, right: &Option<Vec<String>>, ignore_case| {
            left.as_ref()
                .zip(right.as_ref())
                .is_some_and(|(left, right)| {
                    left.iter().all(|left| {
                        !right.iter().any(|right| {
                            left == right
                                || (ignore_case && left.to_lowercase() == right.to_lowercase())
                        })
                    })
                })
        };
        // 两组条件均允许 Windows 时，按小写比较文件名。
        let windows = [self.platforms, other.platforms]
            .into_iter()
            .flatten()
            .all(|platforms| platforms.contains(Platform::Windows));
        disjoint(&self.extensions, &other.extensions, true)
            || disjoint(&self.languages, &other.languages, false)
            || disjoint(&self.file_names, &other.file_names, windows)
            || self.settings.iter().flatten().any(|(key, values)| {
                other
                    .settings
                    .as_ref()
                    .and_then(|settings| settings.get(key))
                    .is_some_and(|other| values.iter().all(|value| !other.contains(value)))
            })
            || self
                .remote
                .zip(other.remote)
                .is_some_and(|(left, right)| left != right)
            || self
                .platforms
                .zip(other.platforms)
                .is_some_and(|(left, right)| left.without(right) == left)
    }

    /// 读取条目的 `when` 字段，没有时返回始终成立的条件。
    pub(super) fn parse(item: &Json) -> Option<Self> {
        item.get("when")
            .map_or_else(|| Some(Self::default()), Self::parse_object)
    }

    /// 读取菜单、按钮、命令和快捷键使用的条件对象，不接受 `values`。
    pub(super) fn parse_object(when: &Json) -> Option<Self> {
        Self::parse_with(when, false)
    }

    /// 读取对话框行的 `when` 字段，接受 `values`。
    pub(super) fn parse_row(item: &Json) -> Option<Self> {
        item.get("when").map_or_else(
            || Some(Self::default()),
            |when| Self::parse_with(when, true),
        )
    }

    fn parse_with(when: &Json, allow_values: bool) -> Option<Self> {
        let name = |name: &str| !name.contains('/') && relative_path(name).is_some();
        let list = |field, valid: &dyn Fn(&str) -> bool| {
            let values = strings(when, field)?;
            values
                .iter()
                .all(|value| valid(value))
                .then(|| when.get(field).map(|_| values))
        };
        let allowed = if allow_values {
            ROW_WHEN_FIELDS
        } else {
            WHEN_FIELDS
        };
        if when
            .as_object()?
            .keys()
            .any(|field| !allowed.contains(&field.as_str()))
        {
            return None;
        }
        Some(Self {
            languages: list("languages", &valid_language_id)?,
            extensions: list("extensions", &valid_extension)?,
            file_names: list("fileNames", &name)?,
            project_files: list("projectFiles", &valid_project_file)?,
            git_hosts: list("gitHosts", &|host| {
                git_host_setting(host).is_some() || valid_host_pattern(host)
            })?,
            settings: value_map(when.get("settings"))?,
            values: if allow_values {
                value_map(when.get("values"))?
            } else {
                None
            },
            remote: match when.get("remote") {
                Some(value) => Some(value.as_bool()?),
                None => None,
            },
            platforms: match when.get("platforms") {
                Some(_) => Some(Platforms::read(when, Platforms::ALL)?),
                None => None,
            },
        })
    }

    /// `settings` 中的键是否均为本插件的非机密设置，且取值类型与设置一致，`gitHosts` 引用的
    /// 设置是否均为本插件的字符串设置。
    pub(super) fn settings_valid(&self, settings: &[Setting]) -> bool {
        let values_valid = self.settings.iter().flatten().all(|(key, values)| {
            settings.iter().any(|setting| {
                setting.key == *key
                    && !setting.is_secret()
                    && values.iter().all(|value| setting.accepts_type(value))
            })
        });
        let hosts_valid = self
            .git_hosts
            .iter()
            .flatten()
            .filter_map(|host| git_host_setting(host))
            .all(|key| {
                settings
                    .iter()
                    .any(|setting| setting.key == key && setting.kind == SettingType::String)
            });
        values_valid && hosts_valid
    }

    /// `values` 中的键是否均为对话框中出现的非机密设置或输入，且取值类型与之一致。
    pub(super) fn values_valid(&self, settings: &[&Setting], inputs: &[&Input]) -> bool {
        self.values.iter().flatten().all(|(key, values)| {
            let setting = settings.iter().find(|setting| setting.key == *key);
            let input = inputs.iter().find(|input| input.key == *key);
            match (setting, input) {
                (Some(setting), _) if !setting.is_secret() => {
                    values.iter().all(|value| setting.accepts_type(value))
                }
                (_, Some(input)) if !input.is_secret() => {
                    values.iter().all(|value| input.accepts_type(value))
                }
                _ => false,
            }
        })
    }

    /// 按设置的当前值判断 `settings` 是否成立。
    pub fn settings_hold<'a>(&self, current: impl Fn(&str) -> Option<&'a Json>) -> bool {
        self.settings.iter().flatten().all(|(key, values)| {
            current(key).is_some_and(|value| values.iter().any(|candidate| candidate == value))
        })
    }

    /// 按对话框中当前显示的值判断 `values` 是否成立。
    pub fn values_hold(&self, current: impl Fn(&str) -> Option<Json>) -> bool {
        self.values
            .iter()
            .flatten()
            .all(|(key, values)| current(key).is_some_and(|value| values.contains(&value)))
    }
}

/// 读取键到一个值或一组值的对象，值只能是布尔、有限数或字符串。
fn value_map(value: Option<&Json>) -> Option<Option<BTreeMap<String, Vec<Json>>>> {
    let Some(value) = value else {
        return Some(None);
    };
    let scalar = |value: &Json| match value {
        Json::Bool(_) | Json::String(_) => Some(value.clone()),
        Json::Number(number) if number.is_finite() => Some(value.clone()),
        _ => None,
    };
    let mut map = BTreeMap::new();
    for (key, entry) in value.as_object()? {
        let values = match entry.as_array() {
            Some([]) => return None,
            Some(items) => items.iter().map(scalar).collect::<Option<Vec<_>>>()?,
            None => vec![scalar(entry)?],
        };
        map.insert(key.clone(), values);
    }
    Some(Some(map))
}

/// `projectFiles` 中的路径：不以 `/` 开头，不含 `\`、`.`、`..` 或空段，至多 8 段。
pub(super) fn valid_project_file(text: &str) -> bool {
    text.split('/').count() <= MAX_PROJECT_FILE_SEGMENTS
        && relative_path(&text.replace('*', "x")).is_some()
}

/// `gitHosts` 中的主机模式：非空，只含小写 ASCII 字母、数字、`.`、`-` 与 `*`。
fn valid_host_pattern(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-*".contains(&b))
}

/// 返回 `gitHosts` 中 `${setting:<id>}` 写法引用的设置键，其他写法返回 `None`。
pub fn git_host_setting(value: &str) -> Option<&str> {
    let key = value.strip_prefix("${setting:")?.strip_suffix('}')?;
    (!key.is_empty() && !key.contains(['$', '{', '}'])).then_some(key)
}

/// 名称是否匹配路径的一段，`*` 匹配任意长度的文字。
pub fn segment_matches(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}
