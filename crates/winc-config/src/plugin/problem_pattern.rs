//! 解析插件命令声明的问题模式及其捕获组。

use regex::Regex;

use crate::Json;

use super::constraints::regex_error;
use super::issue::{Expected, Issue, Reason, required, unknown_keys};
use super::keys::PROBLEM_PATTERN_FIELDS;

/// 一个命令最多声明的问题模式数。
const MAX_PATTERNS: usize = 4;

/// 用于识别进程输出中问题位置的表达式及其捕获组。
#[derive(Debug, Clone)]
pub struct ProblemPattern {
    regexp: Regex,
    groups: ProblemGroups,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProblemGroups {
    file: usize,
    line: usize,
    column: Option<usize>,
    end_line: Option<usize>,
    end_column: Option<usize>,
    severity: Option<usize>,
    message: usize,
    code: Option<usize>,
}

/// 输出行中捕获到的问题位置和说明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProblemMatch<'a> {
    /// 文件路径，可能相对于命令的工作目录。
    pub file: &'a str,
    /// 起始行号，从一开始。
    pub line: usize,
    /// 起始列号，从一开始。
    pub column: Option<usize>,
    /// 结束行号，从一开始。
    pub end_line: Option<usize>,
    /// 结束列号，从一开始。
    pub end_column: Option<usize>,
    /// 问题级别的原始文本。
    pub severity: Option<&'a str>,
    /// 问题说明。
    pub message: &'a str,
    /// 问题代码。
    pub code: Option<&'a str>,
}

impl PartialEq for ProblemPattern {
    fn eq(&self, other: &Self) -> bool {
        self.regexp.as_str() == other.regexp.as_str() && self.groups == other.groups
    }
}

impl Eq for ProblemPattern {}

impl ProblemPattern {
    /// 读取一个模式或至多 4 个模式的数组，问题的位置相对于该字段。
    pub(super) fn parse_list(value: &Json, notes: &mut Vec<Issue>) -> Result<Vec<Self>, Issue> {
        match value.as_array() {
            Some(items) if items.len() <= MAX_PATTERNS => items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let mut found = Vec::new();
                    let pattern = Self::parse(item, &mut found);
                    notes.extend(found.into_iter().map(|issue| issue.index(index)));
                    pattern.map_err(|issue| issue.index(index))
                })
                .collect(),
            Some(_) => Err(Reason::TooMany(MAX_PATTERNS).into()),
            None => Ok(vec![Self::parse(value, notes)?]),
        }
    }

    fn parse(value: &Json, notes: &mut Vec<Issue>) -> Result<Self, Issue> {
        let fields = value
            .as_object()
            .ok_or_else(|| Issue::from(Reason::Type(Expected::Object)))?;
        notes.extend(unknown_keys(value, PROBLEM_PATTERN_FIELDS));
        let pattern = required(value, "regexp")?
            .as_str()
            .ok_or_else(|| Issue::from(Reason::Type(Expected::String)).at("regexp"))?;
        if pattern.len() > 1024 {
            return Err(Issue::from(Reason::TooLong(1024)).at("regexp"));
        }
        let regexp = Regex::new(pattern)
            .map_err(|error| Issue::from(Reason::BadRegex(regex_error(&error))).at("regexp"))?;
        let group = |field: &'static str| {
            let value = fields.get(field).ok_or(Reason::Missing(field))?;
            value
                .as_number()
                .and_then(|value| (1_u8..=9).find(|&index| f64::from(index) == value))
                .map(usize::from)
                .filter(|&index| index < regexp.captures_len())
                .ok_or_else(|| Issue::from(Reason::Group).at(field))
        };
        let optional = |field: &'static str| match fields.get(field) {
            Some(_) => group(field).map(Some),
            None => Ok(None),
        };
        let groups = ProblemGroups {
            file: group("file")?,
            line: group("line")?,
            column: optional("column")?,
            end_line: optional("endLine")?,
            end_column: optional("endColumn")?,
            severity: optional("severity")?,
            message: group("message")?,
            code: optional("code")?,
        };
        Ok(Self { regexp, groups })
    }

    /// 在单行纯文本中提取第一个有效问题。
    pub fn captures<'a>(&self, line: &'a str) -> Option<ProblemMatch<'a>> {
        let captures = self.regexp.captures(line)?;
        let get = |index| captures.get(index).map(|value| value.as_str());
        let number = |index| get(index)?.parse::<usize>().ok().filter(|&n| n > 0);
        let groups = self.groups;
        Some(ProblemMatch {
            file: get(groups.file).filter(|file| !file.is_empty())?,
            line: number(groups.line)?,
            column: groups.column.and_then(number),
            end_line: groups.end_line.and_then(number),
            end_column: groups.end_column.and_then(number),
            severity: groups.severity.and_then(get),
            message: get(groups.message)?,
            code: groups.code.and_then(get),
        })
    }
}
