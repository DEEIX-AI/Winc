//! Node 版本号与版本范围的轻量比较。
//!
//! 支持 `package.json` 的 `engines.node` 常见写法：`||` 分隔的多个范围、空格或逗号分隔的条件、
//! 比较运算符（`>=`、`>`、`<=`、`<`、`=`）、`^`、`~`、连字符区间和通配（`16.x`、`*`）。pin 文件
//! 中的 `16`、`16.20` 按前缀语义匹配。无法解析的写法返回 `None`，调用方按无约束处理。

use std::fmt;

/// 版本号 `major.minor.patch`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Version {
    pub(crate) major: u64,
    pub(crate) minor: u64,
    pub(crate) patch: u64,
}

impl Version {
    /// 全部为 0 的占位版本，用于只检查约束能否解析。
    pub(crate) const ZERO: Version = Version {
        major: 0,
        minor: 0,
        patch: 0,
    };
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// 解析完整版本号 `major.minor.patch`：可带 `v` 前缀，忽略 `-` 或 `+` 之后的后缀。
pub(crate) fn parse(text: &str) -> Option<Version> {
    let text = text.trim();
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let core = text.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = digits(parts.next()?)?;
    let minor = digits(parts.next()?)?;
    let patch = digits(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some(Version {
        major,
        minor,
        patch,
    })
}

/// 是否为 pin 文件中的数值版本写法：`v?X[.Y[.Z]]`，后两段可用 `x`/`*` 通配。nvm 别名
/// （`lts/*`、`node`、`stable` 等）等其他写法返回 `false`。
pub(crate) fn is_pin(text: &str) -> bool {
    let text = text.trim();
    parse_partial(text).is_some_and(|partial| partial.major.is_some())
}

/// `version` 是否满足范围 `range`；`range` 无法解析时返回 `None`。
pub(crate) fn matches(range: &str, version: &Version) -> Option<bool> {
    let range = range.trim();
    if range.is_empty() {
        return None;
    }
    for group in range.split("||") {
        let comparators = parse_group(group.trim())?;
        if comparators
            .iter()
            .all(|comparator| comparator.matches(version))
        {
            return Some(true);
        }
    }
    Some(false)
}

fn digits(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// 可能缺少后两段、或者用 `x`/`*` 通配的版本写法。
#[derive(Debug, Clone, Copy)]
struct Partial {
    major: Option<u64>,
    minor: Option<u64>,
    patch: Option<u64>,
}

impl Partial {
    fn lower(&self) -> Version {
        Version {
            major: self.major.unwrap_or(0),
            minor: self.minor.unwrap_or(0),
            patch: self.patch.unwrap_or(0),
        }
    }

    /// 不包含本段范围的下一个版本：`16` → `17.0.0`，`16.20` → `16.21.0`。
    fn next(&self) -> Option<Version> {
        match (self.major, self.minor, self.patch) {
            (None, _, _) => None,
            (Some(major), None, _) => Some(Version {
                major: major + 1,
                minor: 0,
                patch: 0,
            }),
            (Some(major), Some(minor), None) => Some(Version {
                major,
                minor: minor + 1,
                patch: 0,
            }),
            (Some(major), Some(minor), Some(patch)) => Some(Version {
                major,
                minor,
                patch: patch + 1,
            }),
        }
    }

    fn is_full(&self) -> bool {
        self.major.is_some() && self.minor.is_some() && self.patch.is_some()
    }
}

#[derive(Debug, Clone, Copy)]
enum Comparator {
    AtLeast(Version),
    Above(Version),
    AtMost(Version),
    Below(Version),
    Exact(Version),
}

impl Comparator {
    fn matches(&self, version: &Version) -> bool {
        match self {
            Comparator::AtLeast(bound) => version >= bound,
            Comparator::Above(bound) => version > bound,
            Comparator::AtMost(bound) => version <= bound,
            Comparator::Below(bound) => version < bound,
            Comparator::Exact(bound) => version == bound,
        }
    }
}

fn parse_partial(text: &str) -> Option<Partial> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let core = text.split(['-', '+']).next().unwrap_or(text);
    if core.is_empty() {
        return None;
    }
    let mut parts = core.split('.');
    let major = parse_part(parts.next()?)?;
    let minor = match parts.next() {
        Some(part) => parse_part(part)?,
        None => None,
    };
    let patch = match parts.next() {
        Some(part) => parse_part(part)?,
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    if major.is_none() && (minor.is_some() || patch.is_some()) {
        return None;
    }
    if minor.is_none() && patch.is_some() {
        return None;
    }
    Some(Partial {
        major,
        minor,
        patch,
    })
}

/// 版本的一段：数字，或者 `x`/`*` 通配；其他写法返回 `None`。
fn parse_part(text: &str) -> Option<Option<u64>> {
    match text {
        "x" | "X" | "*" => Some(None),
        _ => digits(text).map(Some),
    }
}

fn parse_group(group: &str) -> Option<Vec<Comparator>> {
    if group.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = group
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.is_empty() {
        return None;
    }
    // 运算符与版本之间可以有空白：`>= 16.20.0`。
    let mut merged: Vec<String> = Vec::new();
    let mut tokens = tokens.iter();
    while let Some(&token) = tokens.next() {
        if matches!(token, ">" | ">=" | "<" | "<=" | "=" | "^" | "~") {
            let version = tokens.next()?;
            merged.push(format!("{token}{version}"));
        } else {
            merged.push(token.to_owned());
        }
    }
    let mut comparators = Vec::new();
    let mut index = 0;
    while index < merged.len() {
        if index + 2 < merged.len() && merged[index + 1] == "-" {
            let low = parse_partial(&merged[index])?;
            let high = parse_partial(&merged[index + 2])?;
            append_hyphen(&mut comparators, &low, &high);
            index += 3;
            continue;
        }
        append_token(&mut comparators, &merged[index])?;
        index += 1;
    }
    Some(comparators)
}

/// 连字符区间 `low - high`：`low` 作下界，`high` 按写出的精度作上界。
fn append_hyphen(comparators: &mut Vec<Comparator>, low: &Partial, high: &Partial) {
    if low.major.is_some() {
        comparators.push(Comparator::AtLeast(low.lower()));
    }
    if high.major.is_some() {
        match (high.is_full(), high.next()) {
            (true, _) => comparators.push(Comparator::AtMost(high.lower())),
            (false, Some(next)) => comparators.push(Comparator::Below(next)),
            (false, None) => {}
        }
    }
}

fn append_token(comparators: &mut Vec<Comparator>, token: &str) -> Option<()> {
    let (operator, rest) = if let Some(rest) = token.strip_prefix(">=") {
        (">=", rest)
    } else if let Some(rest) = token.strip_prefix("<=") {
        ("<=", rest)
    } else if let Some(rest) = token.strip_prefix('>') {
        (">", rest)
    } else if let Some(rest) = token.strip_prefix('<') {
        ("<", rest)
    } else if let Some(rest) = token.strip_prefix('=') {
        ("=", rest)
    } else if let Some(rest) = token.strip_prefix('^') {
        ("^", rest)
    } else if let Some(rest) = token.strip_prefix('~') {
        ("~", rest)
    } else {
        ("", token)
    };
    if rest.is_empty() {
        return None;
    }
    let partial = parse_partial(rest)?;
    match operator {
        "" | "=" => match (partial.is_full(), partial.next()) {
            (true, _) => comparators.push(Comparator::Exact(partial.lower())),
            (false, Some(next)) => {
                if partial.major.is_some() {
                    comparators.push(Comparator::AtLeast(partial.lower()));
                }
                comparators.push(Comparator::Below(next));
            }
            // `*`：任意版本。
            (false, None) => {}
        },
        ">=" => {
            if partial.major.is_some() {
                comparators.push(Comparator::AtLeast(partial.lower()));
            }
        }
        ">" => match partial.is_full() {
            true => comparators.push(Comparator::Above(partial.lower())),
            false => {
                if let Some(next) = partial.next() {
                    comparators.push(Comparator::AtLeast(next));
                }
            }
        },
        "<" => {
            if partial.major.is_some() {
                comparators.push(Comparator::Below(partial.lower()));
            }
        }
        "<=" => match partial.is_full() {
            true => comparators.push(Comparator::AtMost(partial.lower())),
            false => {
                if let Some(next) = partial.next() {
                    comparators.push(Comparator::Below(next));
                }
            }
        },
        "^" => {
            if let Some(major) = partial.major {
                let lower = partial.lower();
                let upper = match (major, partial.minor, partial.patch) {
                    (0, Some(0), Some(_)) => Version {
                        major: 0,
                        minor: 0,
                        patch: lower.patch + 1,
                    },
                    (0, Some(0), None) => Version {
                        major: 0,
                        minor: 1,
                        patch: 0,
                    },
                    (0, Some(minor), _) => Version {
                        major: 0,
                        minor: minor + 1,
                        patch: 0,
                    },
                    (0, None, _) => Version {
                        major: 1,
                        minor: 0,
                        patch: 0,
                    },
                    (major, _, _) => Version {
                        major: major + 1,
                        minor: 0,
                        patch: 0,
                    },
                };
                comparators.push(Comparator::AtLeast(lower));
                comparators.push(Comparator::Below(upper));
            }
        }
        "~" => {
            if let Some(major) = partial.major {
                let lower = partial.lower();
                let upper = match partial.minor {
                    Some(minor) => Version {
                        major,
                        minor: minor + 1,
                        patch: 0,
                    },
                    None => Version {
                        major: major + 1,
                        minor: 0,
                        patch: 0,
                    },
                };
                comparators.push(Comparator::AtLeast(lower));
                comparators.push(Comparator::Below(upper));
            }
        }
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        parse(text).expect("valid version")
    }

    #[test]
    fn matches_common_node_version_ranges() {
        let v = version("16.20.2");
        assert_eq!(matches("16", &v), Some(true));
        assert_eq!(matches("16.20", &v), Some(true));
        assert_eq!(matches("16.20.2", &v), Some(true));
        assert_eq!(matches("v16.20.2", &v), Some(true));
        assert_eq!(matches("16.x", &v), Some(true));
        assert_eq!(matches("16.21", &v), Some(false));
        assert_eq!(matches(">=16 <17", &v), Some(true));
        assert_eq!(matches(">=16.20.2, <18", &v), Some(true));
        assert_eq!(matches(">= 17", &v), Some(false));
        assert_eq!(matches("^16", &v), Some(true));
        assert_eq!(matches("~16.20", &v), Some(true));
        assert_eq!(matches("~16.21", &v), Some(false));
        assert_eq!(matches("14 - 16", &v), Some(true));
        assert_eq!(matches("16.20.2 - 18.0.0", &v), Some(true));
        assert_eq!(matches("^14 || ^16", &v), Some(true));
        assert_eq!(matches("*", &v), Some(true));
        assert_eq!(matches(">=18", &version("18.19.0")), Some(true));
        assert_eq!(matches(">=18", &version("20.11.0")), Some(true));
        assert_eq!(matches("^0.2.3", &version("0.2.9")), Some(true));
        assert_eq!(matches("^0.2.3", &version("0.3.0")), Some(false));
        assert_eq!(matches(">16", &version("16.20.2")), Some(false));
        assert_eq!(matches(">16", &version("17.0.0")), Some(true));
        assert_eq!(matches("<=16", &version("16.20.2")), Some(true));
        assert_eq!(matches("<=16", &version("17.0.0")), Some(false));
        // 别名和无法解析的写法不当作约束。
        assert_eq!(matches("lts/*", &v), None);
        assert_eq!(matches("node", &v), None);
        assert_eq!(matches(">=16 invalid", &v), None);
        assert_eq!(matches("", &v), None);

        // pin 文件只接受数值版本写法，nvm 别名不解析为版本。
        assert!(is_pin("16"));
        assert!(is_pin("v16.20"));
        assert!(is_pin("v16.20.2"));
        assert!(is_pin("16.x"));
        assert!(!is_pin("lts/*"));
        assert!(!is_pin("node"));
        assert!(!is_pin("stable"));
        assert!(!is_pin("16.20.2.1"));
        assert!(!is_pin(">=16"));
    }
}
