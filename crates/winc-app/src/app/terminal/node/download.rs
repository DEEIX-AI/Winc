//! 下载官方的 Node.js 版本：从 <https://nodejs.org/dist/> 读取版本列表，下载当前平台的归档，
//! 用 SHASUMS256.txt 校验后解压到 Winc 的托管目录（`<cache_dir>/node/v<版本>`）。
//!
//! 同一时间只进行一个下载（[`DownloadState::active`]）。下载在线程池中的后台线程执行，进展经
//! [`DownloadEvent`] 送回界面线程；选择与提示在 [`App`] 的方法里处理。

#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：下载的 Node.js 归档与解压结果都在本机托管目录中"
)]

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::Duration;

use sha2::{Digest, Sha256};
use winc_backend::fs;
use winc_config::Json;
use winc_i18n::t;

use super::found;
use super::semver::{self, Version};
use crate::app::lifecycle::notice::NoticeKind;
use crate::app::{App, Focus, UserEvent};
use crate::web::Failure;

/// 官方分发的根地址；归档、索引与校验和都在其下。
const DIST: &str = "https://nodejs.org/dist/";

/// 版本索引（`<dist>/index.json`）的地址。
const INDEX_URL: &str = "https://nodejs.org/dist/index.json";

/// 索引最长等待时间（秒）。
const INDEX_TIMEOUT: u64 = 30;

/// 索引内容的长度上限：当前约 350 KiB，留出增长余量。
const INDEX_LIMIT: u64 = 4 * 1024 * 1024;

/// 校验和文件的长度上限。
const SHASUMS_LIMIT: u64 = 1024 * 1024;

/// 下载归档与校验和的最长等待时间（秒）。
const DOWNLOAD_TIMEOUT: u64 = 600;

/// 下载期间报告进度的间隔。
const PROGRESS_POLL: Duration = Duration::from_millis(200);

/// 一个可以下载的 Node 版本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Release {
    /// 版本号（不带 `v` 前缀）。
    pub(crate) version: Version,
    /// 长期支持版本的代号（如 `Iron`）；不是 LTS 版本时为 `None`。
    pub(crate) lts: Option<String>,
    /// 发布日期（`YYYY-MM-DD`）。
    pub(crate) date: Option<String>,
}

impl Release {
    /// 版本说明：LTS 代号与发布日期，都没有时为空。
    pub(crate) fn detail(&self) -> String {
        match (&self.lts, &self.date) {
            (Some(lts), Some(date)) => format!("{lts} · {date}"),
            (Some(lts), None) => lts.clone(),
            (None, Some(date)) => date.clone(),
            (None, None) => String::new(),
        }
    }
}

/// 当前系统的 Node.js 分发布局。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlatformSpec {
    /// `index.json` 中 `files` 列出的本平台标识。
    pub(crate) marker: &'static str,
    /// 归档文件名中的平台部分（`node-v{版本}-<triple>.<ext>`）。
    pub(crate) triple: &'static str,
    /// 归档扩展名：`zip` 或 `tar.gz`。
    pub(crate) ext: &'static str,
    /// 解压后的顶层目录中 node 可执行文件的相对路径。
    pub(crate) exe: &'static str,
}

/// 按操作系统 `os` 与架构 `arch`（`std::env::consts` 的写法）选分发布局；没有官方构建时返回
/// `None`。
pub(crate) fn platform_spec_for(os: &str, arch: &str) -> Option<PlatformSpec> {
    let (marker, triple, ext, exe) = match (os, arch) {
        ("windows", "x86_64") => ("win-x64-zip", "win-x64", "zip", "node.exe"),
        ("windows", "aarch64") => ("win-arm64-zip", "win-arm64", "zip", "node.exe"),
        ("macos", "x86_64") => ("osx-x64-tar", "darwin-x64", "tar.gz", "bin/node"),
        ("macos", "aarch64") => ("osx-arm64-tar", "darwin-arm64", "tar.gz", "bin/node"),
        ("linux", "x86_64") => ("linux-x64", "linux-x64", "tar.gz", "bin/node"),
        ("linux", "aarch64") => ("linux-arm64", "linux-arm64", "tar.gz", "bin/node"),
        _ => return None,
    };
    Some(PlatformSpec {
        marker,
        triple,
        ext,
        exe,
    })
}

/// 当前系统的分发布局。
pub(crate) fn platform_spec() -> Option<PlatformSpec> {
    platform_spec_for(std::env::consts::OS, std::env::consts::ARCH)
}

/// 解析完整的数字版本号 `v?X.Y.Z`；预发布版本（带 `-` 等后缀）与不完整的写法返回 `None`。
pub(crate) fn normalize_version(text: &str) -> Option<Version> {
    let text = text.trim();
    let core = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let valid = parts
        .iter()
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if !valid {
        return None;
    }
    semver::parse(core)
}

/// 归档的文件名：`node-v{版本}-{平台}.{扩展名}`。
pub(crate) fn archive_name(version: &str, spec: &PlatformSpec) -> String {
    format!("node-v{version}-{}.{}", spec.triple, spec.ext)
}

/// 归档的下载地址。
pub(crate) fn archive_url(version: &str, spec: &PlatformSpec) -> String {
    format!("{DIST}v{version}/{}", archive_name(version, spec))
}

/// 该版本校验和文件（`SHASUMS256.txt`）的地址。
pub(crate) fn shasums_url(version: &str) -> String {
    format!("{DIST}v{version}/SHASUMS256.txt")
}

/// 从 `SHASUMS256.txt` 的内容里找出文件 `filename` 的 SHA-256（小写十六进制）。
pub(crate) fn expected_sha(shasums: &str, filename: &str) -> Option<String> {
    shasums.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let sha = fields.next()?;
        let name = fields.next()?;
        let name = name.trim_start_matches('*');
        let valid = sha.len() == 64 && sha.bytes().all(|byte| byte.is_ascii_hexdigit());
        (valid && name == filename).then(|| sha.to_ascii_lowercase())
    })
}

/// 计算文件 `path` 的 SHA-256（小写十六进制）。
fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// 核对文件 `path` 的 SHA-256 是否与 `expected` 一致。
pub(crate) fn verify_sha256(path: &Path, expected: &str) -> Result<(), InstallError> {
    let actual = sha256_file(path).map_err(|error| InstallError::Other(error.to_string()))?;
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(InstallError::Sha)
    }
}

/// 解析 `index.json`：只保留当前平台有官方构建、版本号为完整数字版本的条目，保持原顺序。
///
/// # Errors
///
/// 内容不是 UTF-8 或不是 JSON 数组时返回 [`Failure::Invalid`]。
pub(crate) fn parse_index(bytes: &[u8], spec: &PlatformSpec) -> Result<Vec<Release>, Failure> {
    let text = std::str::from_utf8(bytes).map_err(|_| Failure::Invalid)?;
    let value = Json::parse(text).ok_or(Failure::Invalid)?;
    let items = value.as_array().ok_or(Failure::Invalid)?;
    let mut releases = Vec::new();
    for item in items {
        let Some(version) = item
            .get("version")
            .and_then(Json::as_str)
            .and_then(normalize_version)
        else {
            continue;
        };
        let supported = item
            .get("files")
            .and_then(Json::as_array)
            .is_some_and(|files| files.iter().any(|file| file.as_str() == Some(spec.marker)));
        if !supported {
            continue;
        }
        let lts = item.get("lts").and_then(Json::as_str).map(str::to_owned);
        let date = item.get("date").and_then(Json::as_str).map(str::to_owned);
        releases.push(Release { version, lts, date });
    }
    Ok(releases)
}

/// 下载安装过程中的阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// 正在下载归档；参数为百分比（0 到 99）。
    Downloading(u8),
    /// 正在校验归档的 SHA-256。
    Verifying,
    /// 正在解压并放入托管目录。
    Extracting,
}

/// 下载或安装失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InstallError {
    /// 获取版本列表、校验和或归档失败；内容为给用户看的原因。
    Fetch(String),
    /// 归档的 SHA-256 与 `SHASUMS256.txt` 中的不一致。
    Sha,
    /// 本机没有 `tar` 命令。
    TarMissing,
    /// `tar` 解压失败；内容为错误输出。
    Tar(String),
    /// 其他失败（文件操作、归档结构不符）；内容为给用户看的原因。
    Other(String),
}

/// 后台下载送回界面线程的事件。
#[derive(Debug)]
pub(crate) enum DownloadEvent {
    /// 下载进度。
    Progress { version: String, percent: u8 },
    /// 开始校验。
    Verifying { version: String },
    /// 开始解压。
    Extracting { version: String },
    /// 已下载、校验并解压到托管目录。
    Done { version: String, exe: PathBuf },
    /// 失败。
    Failed {
        version: String,
        error: InstallError,
    },
}

/// 正在进行的下载。
#[derive(Debug, Clone)]
pub(crate) struct ActiveDownload {
    /// 下载的版本（不带 `v`）。
    pub(crate) version: String,
    /// 当前阶段。
    pub(crate) stage: Stage,
    /// 发起下载时的会话键；完成时会话仍相同时才切换到新版本。
    pub(crate) key: Option<PathBuf>,
}

/// Node 下载的状态：读到的版本列表与正在进行的下载。
#[derive(Debug, Default)]
pub(crate) struct DownloadState {
    /// 最近一次从索引读到的可下载版本（最新在前）；还没成功读过时为 `None`。
    pub(crate) releases: Option<Vec<Release>>,
    /// 正在后台获取索引。
    pub(crate) fetching: bool,
    /// 正在进行的下载（同一时间只有一个）。
    pub(crate) active: Option<ActiveDownload>,
}

/// 取回并解析当前平台的版本列表；失败时返回给用户看的原因。
pub(crate) fn fetch_index() -> Result<Vec<Release>, String> {
    let spec =
        platform_spec().ok_or_else(|| t!("terminal-node-download-unsupported").to_owned())?;
    let bytes =
        crate::web::fetch(INDEX_URL, INDEX_TIMEOUT, Some(INDEX_LIMIT)).map_err(|e| e.message())?;
    parse_index(&bytes, &spec).map_err(|e| e.message())
}

/// 下载期间输入框的提示：正在进行的下载阶段，否则为选择版本的提示。
pub(crate) fn placeholder(download: &DownloadState) -> String {
    match download.active.as_ref() {
        Some(active) => match active.stage {
            Stage::Downloading(percent) => t!(
                "terminal-node-download-progress",
                version = active.version.clone(),
                percent = percent
            ),
            Stage::Verifying => t!(
                "terminal-node-download-verifying",
                version = active.version.clone()
            ),
            Stage::Extracting => t!(
                "terminal-node-download-extracting",
                version = active.version.clone()
            ),
        },
        None => t!("terminal-node-download-placeholder").to_owned(),
    }
}

/// 查询归档的长度（字节），用于计算下载百分比；查不到时为 `None`。
fn remote_length(url: &str) -> Option<u64> {
    let output = crate::web::curl()
        .args([
            "--head",
            "--silent",
            "--show-error",
            "--location",
            "--max-time",
            "20",
        ])
        .arg(url)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .filter_map(|(_, value)| value.trim().parse::<u64>().ok())
        .next_back()
}

/// 把 `url` 下载到 `path`：优先使用 `curl`，未安装时使用 `wget`。
///
/// 下载期间每隔 [`PROGRESS_POLL`] 按文件大小与 `length` 报告进度。
fn download_file(
    url: &str,
    path: &Path,
    length: Option<u64>,
    progress: &mut dyn FnMut(Stage),
) -> Result<(), InstallError> {
    let timeout = DOWNLOAD_TIMEOUT.to_string();
    let mut curl = crate::web::curl();
    let proxied = winc_editor::proxy::configured(&curl);
    let spawned = curl
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--max-time", &timeout, "--output"])
        .arg(path)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let (child, wget) = match spawned {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let child = crate::web::wget()
                .args(["--quiet", "--timeout", &timeout, "--output-document"])
                .arg(path)
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|error| InstallError::Other(error.to_string()))?;
            (child, true)
        }
        result => (
            result.map_err(|error| InstallError::Other(error.to_string()))?,
            false,
        ),
    };
    let output = watch_download(child, path, length, progress)?;
    if output.status.success() {
        return Ok(());
    }
    Err(InstallError::Fetch(
        crate::web::failure(&output, wget, proxied).message(),
    ))
}

/// 等下载命令 `child` 结束，期间按 `path` 的大小报告进度，返回命令的输出。
fn watch_download(
    mut child: Child,
    path: &Path,
    length: Option<u64>,
    progress: &mut dyn FnMut(Stage),
) -> Result<std::process::Output, InstallError> {
    progress(Stage::Downloading(0));
    loop {
        let status = child
            .try_wait()
            .map_err(|error| InstallError::Other(error.to_string()))?;
        if status.is_some() {
            break;
        }
        let done = std::fs::metadata(path).map_or(0, |meta| meta.len());
        let percent = length
            .filter(|&total| total > 0)
            .map_or(0, |total| crate::updates::percent(done, total).min(99));
        progress(Stage::Downloading(percent));
        std::thread::sleep(PROGRESS_POLL);
    }
    child
        .wait_with_output()
        .map_err(|error| InstallError::Other(error.to_string()))
}

/// 用系统的 `tar` 解压归档 `archive` 到目录 `dest`；参数按数组传入，不经 shell。
fn extract(archive: &Path, dest: &Path) -> Result<(), InstallError> {
    let flag = if cfg!(windows) { "-xf" } else { "-xzf" };
    let output = crate::web::command("tar")
        .args([flag])
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    match output {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(InstallError::TarMissing),
        Err(error) => Err(InstallError::Tar(error.to_string())),
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = stderr
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map_or_else(|| format!("tar {}", output.status), str::to_owned);
            Err(InstallError::Tar(detail))
        }
    }
}

/// 目录 `dir` 中唯一的顶层目录；没有或不止一个时为 `None`。
fn single_top_dir(dir: &Path) -> io::Result<Option<PathBuf>> {
    let mut dirs = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            dirs.push(entry.path());
        }
    }
    Ok(match dirs.len() {
        1 => dirs.pop(),
        _ => None,
    })
}

/// 下载并安装版本 `version`（`v?X.Y.Z`）到托管目录 `managed` 下的 `v{版本}`，返回 node 可执行
/// 文件；已经装好时直接复用。
///
/// 归档下载到临时目录，先用 `SHASUMS256.txt` 核对 SHA-256，通过后才用系统 `tar` 解压，再把
/// 顶层目录改名为 `v{版本}`。
///
/// # Errors
///
/// 获取索引外的网络请求、校验和不匹配、缺少 `tar`、解压或文件操作失败时返回原因。
pub(crate) fn install_release(
    version: &str,
    spec: &PlatformSpec,
    managed: &Path,
    progress: &mut dyn FnMut(Stage),
) -> Result<PathBuf, InstallError> {
    let invalid = || InstallError::Other(Failure::Invalid.message());
    let version = normalize_version(version)
        .map(|version| version.to_string())
        .ok_or_else(invalid)?;
    let final_dir = managed.join(format!("v{version}"));
    let exe = final_dir.join(spec.exe);
    if fs::is_file(&exe) {
        return Ok(exe);
    }
    std::fs::create_dir_all(managed).map_err(|error| InstallError::Other(error.to_string()))?;
    let temp = tempfile::Builder::new()
        .prefix(".node-")
        .tempdir_in(managed)
        .map_err(|error| InstallError::Other(error.to_string()))?;
    let archive = temp.path().join(archive_name(&version, spec));
    let url = archive_url(&version, spec);
    download_file(&url, &archive, remote_length(&url), progress)?;
    progress(Stage::Verifying);
    let shasums = crate::web::fetch(&shasums_url(&version), INDEX_TIMEOUT, Some(SHASUMS_LIMIT))
        .map_err(|error| InstallError::Fetch(error.message()))?;
    let shasums = std::str::from_utf8(&shasums).map_err(|_| invalid())?;
    let expected = expected_sha(shasums, &archive_name(&version, spec)).ok_or_else(invalid)?;
    verify_sha256(&archive, &expected)?;
    progress(Stage::Extracting);
    let extracted = temp.path().join("extract");
    std::fs::create_dir(&extracted).map_err(|error| InstallError::Other(error.to_string()))?;
    extract(&archive, &extracted)?;
    let top = single_top_dir(&extracted)
        .map_err(|error| InstallError::Other(error.to_string()))?
        .ok_or_else(invalid)?;
    if fs::is_file(&exe) {
        return Ok(exe);
    }
    match std::fs::rename(&top, &final_dir) {
        Ok(()) => {}
        Err(_) if fs::is_file(&exe) => return Ok(exe),
        Err(error) => return Err(InstallError::Other(error.to_string())),
    }
    if fs::is_file(&exe) {
        Ok(exe)
    } else {
        Err(invalid())
    }
}

impl App {
    /// 选中「下载 Node.js 版本…」：列出当前平台可以下载的版本；第一次打开时在后台获取索引。
    pub(in crate::app) fn enter_node_download(&mut self) {
        if platform_spec().is_none() {
            self.flash(t!("terminal-node-download-unsupported"));
            return;
        }
        let cached = self.terminal.node.download.releases.clone();
        let Some(list) = self.overlays.picker.node.as_mut() else {
            return;
        };
        list.download = true;
        list.loading = cached.is_none();
        list.releases = cached.unwrap_or_default();
        list.typed = None;
        self.overlays.picker.input.set_text("");
        self.picker_refresh();
        self.request_redraw();
        if self.terminal.node.download.releases.is_none() {
            self.spawn_node_index();
        }
    }

    /// 在后台获取 Node 版本列表；已经获取过或正在获取时不重复。
    fn spawn_node_index(&mut self) {
        if self.terminal.node.download.fetching {
            return;
        }
        self.terminal.node.download.fetching = true;
        match self.link.proxy.clone() {
            Some(proxy) => winc_editor::background::spawn_blocking(move || {
                let result = fetch_index();
                let _ = proxy.send_event(UserEvent::NodeIndex(result));
            }),
            None => {
                let result = fetch_index();
                self.node_index_loaded(result);
            }
        }
    }

    /// 后台取回了版本列表：填入下载模式的面板并刷新；失败时提示原因并回到原来的列表。
    pub(in crate::app) fn node_index_loaded(&mut self, result: Result<Vec<Release>, String>) {
        self.terminal.node.download.fetching = false;
        match result {
            Ok(releases) => {
                self.terminal.node.download.releases = Some(releases.clone());
                if let Some(list) = self
                    .overlays
                    .picker
                    .node
                    .as_mut()
                    .filter(|list| list.download)
                {
                    list.releases = releases;
                    list.loading = false;
                    self.picker_refresh();
                }
            }
            Err(error) => {
                self.terminal.node.download.releases = None;
                let in_download = self
                    .overlays
                    .picker
                    .node
                    .as_mut()
                    .filter(|list| list.download);
                if let Some(list) = in_download {
                    list.download = false;
                    list.loading = false;
                    list.releases.clear();
                    self.picker_refresh();
                    self.notify(
                        NoticeKind::Error,
                        t!("terminal-node-download-load-failed", error = error),
                    );
                }
            }
        }
        self.request_redraw();
    }

    /// 接受要下载的版本：先检查是否已有下载在进行，再在后台下载、校验并解压。
    pub(in crate::app) fn start_node_download(&mut self, release: &Release) {
        if self.terminal.node.download.active.is_some() {
            self.flash(t!("terminal-node-download-busy"));
            return;
        }
        let Some(spec) = platform_spec() else {
            self.flash(t!("terminal-node-download-unsupported"));
            return;
        };
        let version = release.version.to_string();
        let Some(managed) = found::managed_dir() else {
            self.notify(
                NoticeKind::Error,
                t!(
                    "terminal-node-download-failed",
                    version = version,
                    error = Failure::Invalid.message()
                ),
            );
            return;
        };
        self.terminal.node.download.active = Some(ActiveDownload {
            version: version.clone(),
            stage: Stage::Downloading(0),
            key: self.session_key(),
        });
        self.request_redraw();
        match self.link.proxy.clone() {
            Some(proxy) => {
                winc_editor::background::spawn_blocking(move || {
                    let result = {
                        let mut progress = |stage: Stage| {
                            let event = match stage {
                                Stage::Downloading(percent) => DownloadEvent::Progress {
                                    version: version.clone(),
                                    percent,
                                },
                                Stage::Verifying => DownloadEvent::Verifying {
                                    version: version.clone(),
                                },
                                Stage::Extracting => DownloadEvent::Extracting {
                                    version: version.clone(),
                                },
                            };
                            let _ = proxy.send_event(UserEvent::NodeDownload(event));
                        };
                        install_release(&version, &spec, &managed, &mut progress)
                    };
                    let event = match result {
                        Ok(exe) => DownloadEvent::Done {
                            version: version.clone(),
                            exe,
                        },
                        Err(error) => DownloadEvent::Failed {
                            version: version.clone(),
                            error,
                        },
                    };
                    let _ = proxy.send_event(UserEvent::NodeDownload(event));
                });
            }
            None => {
                let mut progress = |_stage: Stage| {};
                let event = match install_release(&version, &spec, &managed, &mut progress) {
                    Ok(exe) => DownloadEvent::Done {
                        version: version.clone(),
                        exe,
                    },
                    Err(error) => DownloadEvent::Failed { version, error },
                };
                self.node_download_event(event);
            }
        }
    }

    /// 后台下载的进展、完成或失败：更新进度，完成后切换选择的 Node，失败时提示原因。
    pub(in crate::app) fn node_download_event(&mut self, event: DownloadEvent) {
        match event {
            DownloadEvent::Progress { version, percent } => {
                if let Some(active) = self
                    .terminal
                    .node
                    .download
                    .active
                    .as_mut()
                    .filter(|active| active.version == version)
                {
                    active.stage = Stage::Downloading(percent);
                }
                self.request_redraw();
            }
            DownloadEvent::Verifying { version } => {
                if let Some(active) = self
                    .terminal
                    .node
                    .download
                    .active
                    .as_mut()
                    .filter(|active| active.version == version)
                {
                    active.stage = Stage::Verifying;
                }
                self.request_redraw();
            }
            DownloadEvent::Extracting { version } => {
                if let Some(active) = self
                    .terminal
                    .node
                    .download
                    .active
                    .as_mut()
                    .filter(|active| active.version == version)
                {
                    active.stage = Stage::Extracting;
                }
                self.request_redraw();
            }
            DownloadEvent::Done { version, exe } => {
                let active = self.terminal.node.download.active.take();
                let same_session = active
                    .as_ref()
                    .is_some_and(|active| active.key.is_some() && active.key == self.session_key());
                if same_session {
                    if self
                        .overlays
                        .picker
                        .node
                        .as_ref()
                        .is_some_and(|list| list.download)
                    {
                        self.close_picker();
                        self.set_focus(Focus::Editor);
                    }
                    self.choose_node(Some(exe));
                }
                self.flash(t!("terminal-node-download-done", version = version));
                self.request_redraw();
            }
            DownloadEvent::Failed { version, error } => {
                self.terminal.node.download.active = None;
                let message = match error {
                    InstallError::Sha => t!("terminal-node-download-sha-failed", version = version),
                    InstallError::TarMissing => t!("terminal-node-download-tar-missing").to_owned(),
                    InstallError::Tar(error) => {
                        t!("terminal-node-download-tar-failed", error = error)
                    }
                    InstallError::Fetch(error) | InstallError::Other(error) => t!(
                        "terminal-node-download-failed",
                        version = version,
                        error = error
                    ),
                };
                self.notify(NoticeKind::Error, message);
                self.request_redraw();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_index_filters_platform_and_keeps_valid_versions() {
        let spec = platform_spec_for("windows", "x86_64").expect("spec");
        assert_eq!(spec.marker, "win-x64-zip");
        let index = r#"[
            {"version": "v27.0.0-alpha.0.4.0", "date": "2026-12-17", "files": ["win-x64-zip"], "lts": false},
            {"version": "v26.15.1", "date": "2026-12-17", "files": ["win-x64-zip", "osx-arm64-tar"], "lts": "Lithium"},
            {"version": "v20.11.0", "date": "2024-01-09", "files": ["linux-x64"], "lts": "Iron"},
            {"version": "v18.19.0", "date": "2023-11-29", "files": ["win-x64-zip"], "lts": false},
            {"version": "oops", "files": ["win-x64-zip"], "lts": false}
        ]"#;
        let releases = parse_index(index.as_bytes(), &spec).expect("index");
        assert_eq!(releases.len(), 2);
        assert_eq!(releases[0].version.to_string(), "26.15.1");
        assert_eq!(releases[0].lts.as_deref(), Some("Lithium"));
        assert_eq!(releases[0].detail(), "Lithium · 2026-12-17");
        assert_eq!(releases[1].version.to_string(), "18.19.0");
        assert_eq!(releases[1].lts, None);
        assert_eq!(releases[1].detail(), "2023-11-29");
        assert!(parse_index(b"not json", &spec).is_err());
        assert!(parse_index(b"{\"versions\": []}", &spec).is_err());
        // 没有官方构建的平台与预发布版本的严格校验。
        assert!(platform_spec_for("freebsd", "x86_64").is_none());
        assert!(normalize_version("v27.0.0-alpha.0.4.0").is_none());
        assert!(normalize_version("20.11").is_none());
        assert_eq!(
            normalize_version("v20.11.0").map(|v| v.to_string()),
            Some("20.11.0".to_owned())
        );
    }

    #[test]
    fn urls_and_checksum_verification() {
        let spec = platform_spec_for("linux", "x86_64").expect("spec");
        assert_eq!(
            archive_url("20.11.0", &spec),
            "https://nodejs.org/dist/v20.11.0/node-v20.11.0-linux-x64.tar.gz"
        );
        assert_eq!(
            shasums_url("20.11.0"),
            "https://nodejs.org/dist/v20.11.0/SHASUMS256.txt"
        );
        let mac = platform_spec_for("macos", "aarch64").expect("mac spec");
        assert_eq!(
            archive_url("20.11.0", &mac),
            "https://nodejs.org/dist/v20.11.0/node-v20.11.0-darwin-arm64.tar.gz"
        );
        let shasums = "\
94e443d007e2882f8e5aecc85d978f7591520dc3b642adc7583b3cb0b3fc37d7  node-v20.11.0-darwin-arm64.tar.gz
9556262f6cd4c020af027782afba31ca6d1a37e45ac0b56cecd2d5a4daf720e0  node-v20.11.0-linux-x64.tar.gz
";
        assert_eq!(
            expected_sha(shasums, "node-v20.11.0-linux-x64.tar.gz").as_deref(),
            Some("9556262f6cd4c020af027782afba31ca6d1a37e45ac0b56cecd2d5a4daf720e0")
        );
        assert_eq!(expected_sha(shasums, "node-v20.11.0-win-x64.zip"), None);

        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("archive");
        std::fs::write(&file, b"abc").expect("write file");
        assert!(
            verify_sha256(
                &file,
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            )
            .is_ok()
        );
        assert_eq!(
            verify_sha256(
                &file,
                "0000000000000000000000000000000000000000000000000000000000000000"
            ),
            Err(InstallError::Sha)
        );
    }
}
