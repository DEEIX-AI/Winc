//! 自动解析 Node 版本：读取项目根目录的 pin 文件和 `package.json` 的 `engines.node`，结合用户
//! 的选择与本机已安装的版本决定实际使用的 node，并给出警告。
//!
//! 规则：显式选择存在时用它，不存在时警告并回退自动解析；有 pin 时选匹配 pin 的已装版本
//! （精确版本优先，其次最高），没有匹配时警告并继续回退；有 `engines.node` 时优先满足约束的
//! PATH 节点，否则满足约束的最高已装版本，都不满足时警告并使用 PATH 节点；没有约束时使用 PATH
//! 节点，不额外注入。

use std::path::{Path, PathBuf};

use winc_backend::fs;

use super::found::{self, NodeInstall, NodeSource};
use super::semver::{self, Version};
use winc_config::Json;

/// 根目录中读到的版本要求。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Pins {
    /// pin 文件指定的版本写法（`v?X[.Y[.Z]]` 原文）；没有可解析的 pin 时为 `None`。
    pub(crate) pin: Option<String>,
    /// `package.json` 中 `engines.node` 的约束原文。
    pub(crate) engines: Option<String>,
}

/// 自动解析时发现的问题。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NodeWarning {
    /// pin 文件指定的版本没有安装，值为 pin 原文。
    PinMissing(String),
    /// 用户显式选择的 node 不存在，值为选择的路径。
    ChosenMissing(PathBuf),
    /// 选用的 Node 不满足 `package.json` 的 `engines.node`。
    EnginesMismatch {
        /// `engines.node` 约束原文。
        required: String,
        /// 最终选用的 node 版本。
        version: Version,
    },
}

/// 自动解析的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NodeResolution {
    /// 选用的 node 可执行文件；找不到可用 node 时为 `None`。
    pub(crate) exe: Option<PathBuf>,
    /// 选用的版本；无法得知时为 `None`。
    pub(crate) version: Option<Version>,
    /// 来源；显式选择的路径不在发现结果中时为 `None`。
    pub(crate) source: Option<NodeSource>,
    /// 需要提醒用户的问题。
    pub(crate) warnings: Vec<NodeWarning>,
}

impl NodeResolution {
    /// 没有可用的 node，也没有警告。
    pub(crate) fn none() -> Self {
        Self {
            exe: None,
            version: None,
            source: None,
            warnings: Vec::new(),
        }
    }

    fn from_install(install: Option<&NodeInstall>, warnings: Vec<NodeWarning>) -> Self {
        match install {
            Some(install) => Self {
                exe: Some(install.exe.clone()),
                version: install.version,
                source: Some(install.source),
                warnings,
            },
            None => Self {
                warnings,
                ..Self::none()
            },
        }
    }
}

/// 读取根目录的 pin 文件（`.nvmrc` > `.node-version` > `.tool-versions` 的 `nodejs` 行）与
/// `package.json` 的 `engines.node`。只读根目录，不递归查找。
pub(crate) fn read_pins(root: &Path) -> Pins {
    let pin = first_pin(&root.join(".nvmrc"), false)
        .or_else(|| first_pin(&root.join(".node-version"), false))
        .or_else(|| first_pin(&root.join(".tool-versions"), true));
    let engines = fs::read_to_string(root.join("package.json"))
        .ok()
        .and_then(|text| Json::parse(&text))
        .and_then(|json| {
            json.get("engines")?
                .get("node")?
                .as_str()
                .map(str::to_owned)
        });
    Pins { pin, engines }
}

/// 文件中第一个可解析的数值版本；`.tool-versions` 只看 `nodejs <版本>` 行。
fn first_pin(path: &Path, tool_versions: bool) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let candidate = if tool_versions {
            let mut words = line.split_whitespace();
            if words.next() != Some("nodejs") {
                continue;
            }
            let Some(version) = words.next() else {
                continue;
            };
            version
        } else {
            let Some(first) = line.split_whitespace().next() else {
                continue;
            };
            first
        };
        if semver::is_pin(candidate) {
            return Some(candidate.to_owned());
        }
    }
    None
}

/// 解析实际使用的 node。
///
/// `installs` 按版本从高到低排列（[`found::installations`] 的结果），`chosen` 是用户为当前目录
/// 显式选择的 node 可执行文件。
pub(crate) fn resolve(
    chosen: Option<&Path>,
    pins: &Pins,
    installs: &[NodeInstall],
) -> NodeResolution {
    let windows = cfg!(windows);
    let mut warnings = Vec::new();
    if let Some(chosen) = chosen {
        if fs::is_file(chosen) {
            let key = found::path_key(chosen, windows);
            let matched = installs
                .iter()
                .find(|install| found::path_key(&install.exe, windows) == key);
            let (version, source) = match matched {
                Some(install) => (
                    install.version.or_else(|| found::version_from_path(chosen)),
                    Some(install.source),
                ),
                None => (found::version_from_path(chosen), None),
            };
            return NodeResolution {
                exe: Some(chosen.to_path_buf()),
                version,
                source,
                warnings,
            };
        }
        warnings.push(NodeWarning::ChosenMissing(chosen.to_path_buf()));
    }

    let path_node = installs
        .iter()
        .filter(|install| install.path_rank > 0)
        .min_by_key(|install| install.path_rank);

    if let Some(pin) = &pins.pin
        && semver::is_pin(pin)
    {
        let matching = installs.iter().find(|install| {
            install
                .version
                .is_some_and(|version| semver::matches(pin, &version) == Some(true))
        });
        if let Some(install) = matching {
            return NodeResolution::from_install(Some(install), warnings);
        }
        warnings.push(NodeWarning::PinMissing(pin.clone()));
    }

    if let Some(engines) = &pins.engines
        && semver::matches(engines, &Version::ZERO).is_some()
    {
        let satisfies = |install: &&NodeInstall| {
            install
                .version
                .is_some_and(|version| semver::matches(engines, &version) == Some(true))
        };
        if let Some(node) = path_node.filter(|install| satisfies(install)) {
            return NodeResolution::from_install(Some(node), warnings);
        }
        if let Some(install) = installs.iter().find(satisfies) {
            return NodeResolution::from_install(Some(install), warnings);
        }
        let fallback = path_node.or_else(|| installs.first());
        if let Some(install) = fallback {
            if let Some(version) = install.version {
                warnings.push(NodeWarning::EnginesMismatch {
                    required: engines.clone(),
                    version,
                });
            }
            return NodeResolution::from_install(Some(install), warnings);
        }
        return NodeResolution::from_install(None, warnings);
    }

    NodeResolution::from_install(path_node, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(
        exe: &str,
        version: Option<(u64, u64, u64)>,
        source: NodeSource,
        path_rank: usize,
    ) -> NodeInstall {
        NodeInstall {
            exe: PathBuf::from(exe),
            version: version.map(|(major, minor, patch)| Version {
                major,
                minor,
                patch,
            }),
            source,
            path_rank,
        }
    }

    fn version(major: u64, minor: u64, patch: u64) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    fn installs() -> Vec<NodeInstall> {
        vec![
            install("/bin/node", Some((20, 11, 0)), NodeSource::Path, 1),
            install(
                "/nvm/v18.19.0/bin/node",
                Some((18, 19, 0)),
                NodeSource::Nvm,
                0,
            ),
            install(
                "/nvm/v16.20.2/bin/node",
                Some((16, 20, 2)),
                NodeSource::Nvm,
                0,
            ),
        ]
    }

    #[test]
    fn automatic_resolution_follows_pin_and_engines() {
        let pins = Pins {
            pin: Some("16.20.2".to_owned()),
            engines: None,
        };
        let resolution = resolve(None, &pins, &installs());
        assert_eq!(
            resolution.exe,
            Some(PathBuf::from("/nvm/v16.20.2/bin/node"))
        );
        assert_eq!(resolution.version, Some(version(16, 20, 2)));
        assert_eq!(resolution.source, Some(NodeSource::Nvm));
        assert!(resolution.warnings.is_empty());

        // pin 的版本没有安装：警告并回退到 PATH 节点。
        let pins = Pins {
            pin: Some("14.21.3".to_owned()),
            engines: None,
        };
        let resolution = resolve(None, &pins, &installs());
        assert_eq!(resolution.exe, Some(PathBuf::from("/bin/node")));
        assert_eq!(resolution.version, Some(version(20, 11, 0)));
        assert_eq!(
            resolution.warnings,
            [NodeWarning::PinMissing("14.21.3".to_owned())]
        );

        // engines.node：PATH 节点满足时直接用 PATH 节点。
        let pins = Pins {
            pin: None,
            engines: Some(">=18".to_owned()),
        };
        let resolution = resolve(None, &pins, &installs());
        assert_eq!(resolution.exe, Some(PathBuf::from("/bin/node")));
        assert!(resolution.warnings.is_empty());

        // PATH 节点不满足时选满足约束的最高已装版本。
        let pins = Pins {
            pin: None,
            engines: Some("<19".to_owned()),
        };
        let resolution = resolve(None, &pins, &installs());
        assert_eq!(
            resolution.exe,
            Some(PathBuf::from("/nvm/v18.19.0/bin/node"))
        );
        assert_eq!(resolution.source, Some(NodeSource::Nvm));
        assert!(resolution.warnings.is_empty());

        // 都不满足：警告并使用 PATH 节点。
        let pins = Pins {
            pin: None,
            engines: Some(">=22".to_owned()),
        };
        let resolution = resolve(None, &pins, &installs());
        assert_eq!(resolution.exe, Some(PathBuf::from("/bin/node")));
        assert_eq!(
            resolution.warnings,
            [NodeWarning::EnginesMismatch {
                required: ">=22".to_owned(),
                version: version(20, 11, 0),
            }]
        );

        // 没有约束时使用 PATH 节点。
        let resolution = resolve(None, &Pins::default(), &installs());
        assert_eq!(resolution.exe, Some(PathBuf::from("/bin/node")));
        assert!(resolution.warnings.is_empty());

        // 根目录的 pin 文件与 package.json：.nvmrc 优先，别名不解析为 pin。
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path();
        fs::write(root.join(".nvmrc"), "lts/*\n").expect("write .nvmrc");
        fs::write(root.join(".node-version"), "18.19.0\n").expect("write .node-version");
        fs::write(root.join(".tool-versions"), "nodejs 20.11.0\n").expect("write .tool-versions");
        fs::write(
            root.join("package.json"),
            br#"{"engines":{"node":">=16 <21"}}"#,
        )
        .expect("write package.json");
        let pins = read_pins(root);
        assert_eq!(pins.pin, Some("18.19.0".to_owned()));
        assert_eq!(pins.engines, Some(">=16 <21".to_owned()));
        let resolution = resolve(None, &pins, &installs());
        assert_eq!(
            resolution.exe,
            Some(PathBuf::from("/nvm/v18.19.0/bin/node"))
        );
        assert_eq!(resolution.source, Some(NodeSource::Nvm));
        assert!(resolution.warnings.is_empty());
        fs::write(root.join(".node-version"), "16.20.2\n").expect("write .node-version");
        fs::write(root.join(".nvmrc"), "16.20.2\n").expect("write .nvmrc");
        assert_eq!(read_pins(root).pin, Some("16.20.2".to_owned()));

        // 显式选择：存在的文件直接使用，匹配发现结果时取它的版本与来源。
        let custom = root.join("custom-node");
        fs::write(&custom, b"").expect("write chosen");
        let resolution = resolve(Some(&custom), &Pins::default(), &installs());
        assert_eq!(resolution.exe.as_deref(), Some(custom.as_path()));
        assert!(resolution.warnings.is_empty());
        let installed = root.join("nvm").join("v16.20.2").join("bin").join("node");
        fs::create_dir_all(installed.parent().expect("parent")).expect("create dirs");
        fs::write(&installed, b"").expect("write installed");
        let nvm_install = install(
            installed.to_str().expect("utf-8 path"),
            Some((16, 20, 2)),
            NodeSource::Nvm,
            0,
        );
        let resolution = resolve(Some(&installed), &Pins::default(), &[nvm_install]);
        assert_eq!(resolution.exe, Some(installed.clone()));
        assert_eq!(resolution.version, Some(version(16, 20, 2)));
        assert_eq!(resolution.source, Some(NodeSource::Nvm));

        // 显式选择不存在：警告并回退自动解析。
        let missing = root.join("gone");
        let resolution = resolve(Some(&missing), &Pins::default(), &installs());
        assert_eq!(resolution.exe, Some(PathBuf::from("/bin/node")));
        assert_eq!(resolution.warnings, [NodeWarning::ChosenMissing(missing)]);
    }
}
