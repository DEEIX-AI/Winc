//! Supervised Codex stdio transport. No pipe or process operation runs on the UI thread.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

mod shutdown;
use shutdown::Shutdown;

use crate::protocol::{Protocol, Reply, request};
use crate::*;

const MAX_FRAME: usize = 8 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const BATCH_INTERVAL: Duration = Duration::from_millis(12);
const MAX_PENDING: usize = 64;
#[cfg(target_os = "macos")]
const MACOS_BIN_DIRS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

type Job = (u64, Command);

/// A lazily launched connection to the locally installed Codex App Server.
pub struct CodexProvider(Transport);

struct Transport {
    commands: SyncSender<Job>,
    events: Receiver<Vec<Event>>,
    wake_pending: Arc<AtomicBool>,
    shutdown: Arc<Shutdown>,
    next_id: u64,
}

impl CodexProvider {
    /// Starts the supervisor. Path discovery, workspace validation, and launch are
    /// performed in the background. Dropping the handle requests child teardown.
    ///
    /// # Errors
    /// The supervisor thread could not be created.
    pub fn connect(
        root: PathBuf,
        executable: Option<PathBuf>,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        Transport::connect_in(Backend::Codex, root, false, executable, wake).map(Self)
    }

    /// Starts Codex in Winc's dedicated directory for chats without a workspace.
    /// The directory is prepared on the supervisor thread.
    /// # Errors
    /// The supervisor thread could not be created.
    pub fn connect_standalone(
        root: PathBuf,
        executable: Option<PathBuf>,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        Transport::connect_in(Backend::Codex, root, true, executable, wake).map(Self)
    }
}

pub(crate) fn connect(
    backend: Backend,
    root: PathBuf,
    standalone: bool,
    executable: Option<PathBuf>,
    wake: impl Fn() + Send + 'static,
) -> io::Result<Box<dyn AgentProvider>> {
    Ok(Box::new(Transport::connect_in(
        backend, root, standalone, executable, wake,
    )?))
}

impl Transport {
    fn connect_in(
        backend: Backend,
        root: PathBuf,
        standalone: bool,
        executable: Option<PathBuf>,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let (commands, jobs) = mpsc::sync_channel(32);
        let (out, events) = mpsc::sync_channel(4);
        let wake_pending = Arc::new(AtomicBool::new(false));
        let wake_flag = Arc::clone(&wake_pending);
        let shutdown = Arc::new(Shutdown::default());
        let process_shutdown = Arc::clone(&shutdown);
        thread::Builder::new()
            .name("winc-codex".into())
            .spawn(move || {
                let publish = |events: Vec<Event>| {
                    if events.is_empty() {
                        return Ok(());
                    }
                    // Notify before waiting for capacity too: a sleeping UI cannot
                    // drain a full queue until it has received a wakeup.
                    match out.try_send(events) {
                        Ok(()) => {}
                        Err(TrySendError::Full(events)) => {
                            out.send(events).map_err(|_| ())?;
                        }
                        Err(TrySendError::Disconnected(_)) => return Err(()),
                    }
                    if !wake_flag.swap(true, Ordering::AcqRel) {
                        wake();
                    }
                    Ok(())
                };
                if let Err(failure) = supervise(
                    backend,
                    &root,
                    standalone,
                    executable,
                    jobs,
                    &process_shutdown,
                    &publish,
                ) {
                    let _ = publish(vec![Event::Disconnected(failure)]);
                }
            })?;
        Ok(Self {
            commands,
            events,
            wake_pending,
            shutdown,
            next_id: 2,
        })
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        self.shutdown.stop();
    }
}

impl AgentProvider for CodexProvider {
    fn submit(&mut self, command: Command) -> Result<u64, SubmitError> {
        self.0.submit(command)
    }

    fn drain(&mut self) -> Vec<Event> {
        self.0.drain()
    }
}

impl AgentProvider for Transport {
    fn submit(&mut self, command: Command) -> Result<u64, SubmitError> {
        if matches!(&command, Command::Send { text, .. } | Command::Steer { text, .. } if text.len() > MAX_PROMPT)
        {
            return Err(SubmitError::PromptTooLarge);
        }
        let id = self.next_id;
        self.commands
            .try_send((id, command))
            .map_err(|error| match error {
                TrySendError::Full(_) => SubmitError::Busy,
                TrySendError::Disconnected(_) => SubmitError::Disconnected,
            })?;
        self.next_id += 1;
        Ok(id)
    }

    fn drain(&mut self) -> Vec<Event> {
        self.wake_pending.store(false, Ordering::Release);
        self.events.try_iter().take(4).flatten().collect()
    }
}

struct ProcessGuard<'a>(Child, &'a Shutdown);

impl Drop for ProcessGuard<'_> {
    fn drop(&mut self) {
        self.1.release();
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn supervise(
    backend: Backend,
    root: &Path,
    standalone: bool,
    executable: Option<PathBuf>,
    jobs: Receiver<Job>,
    shutdown: &Shutdown,
    publish: &impl Fn(Vec<Event>) -> Result<(), ()>,
) -> Result<(), Failure> {
    let (executable, args): (PathBuf, &[&str]) = match backend {
        Backend::Codex => (codex_path(executable)?, &["app-server"]),
        Backend::Gemini => (acp_path("gemini")?, &["--acp"]),
        Backend::Antigravity => (acp_path("agy")?, &["acp"]),
        Backend::Claude => (acp_path("claude-agent-acp")?, &[]),
    };
    let root = if standalone {
        standalone_directory(root)?
    } else {
        winc_config::files::canonicalize(root).map_err(|_| Failure::Workspace)?
    };
    if root.to_str().is_none() || !root.is_dir() {
        return Err(Failure::Workspace);
    }
    let mut process = Process::new(executable);
    process
        .args(args)
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "macos")]
    {
        // The npm launcher uses /usr/bin/env node, even when Codex is found by absolute path.
        let path = std::env::var_os("PATH");
        let dirs = path.iter().flat_map(std::env::split_paths);
        let path = std::env::join_paths(dirs.chain(MACOS_BIN_DIRS.map(PathBuf::from)))
            .map_err(|_| Failure::Start)?;
        process.env("PATH", path);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        process.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        process.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let spawned = process.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => Failure::ExecutableNotFound,
        _ => Failure::Start,
    })?;
    let mut child = ProcessGuard(spawned, shutdown);
    shutdown.register(&child.0).map_err(|_| Failure::Start)?;

    let stdin = child.0.stdin.take().ok_or(Failure::Start)?;
    let stdout = child.0.stdout.take().ok_or(Failure::Start)?;
    let mut stderr = child.0.stderr.take().ok_or(Failure::Start)?;
    let (wire_out, outgoing) = mpsc::sync_channel::<Value>(32);
    let (incoming, wire_in) = mpsc::sync_channel(8);
    let incoming_writer = incoming.clone();
    let mut workers = Vec::new();
    let result = (|| {
        workers.push(
            thread::Builder::new()
                .name("winc-codex-stdin".into())
                .spawn(move || {
                    let mut pipe = BufWriter::new(stdin);
                    for value in outgoing {
                        if serde_json::to_writer(&mut pipe, &value).is_err()
                            || pipe.write_all(b"\n").and_then(|()| pipe.flush()).is_err()
                        {
                            let _ = incoming_writer.send(Err(Failure::Exited));
                            break;
                        }
                    }
                })
                .map_err(|_| Failure::Start)?,
        );
        workers.push(
            thread::Builder::new()
                .name("winc-codex-stdout".into())
                .spawn(move || {
                    let mut pipe = BufReader::new(stdout);
                    let mut line = Vec::new();
                    loop {
                        let frame = read_frame(&mut pipe, &mut line);
                        let done = frame.is_err();
                        if incoming.send(frame).is_err() || done {
                            break;
                        }
                    }
                })
                .map_err(|_| Failure::Start)?,
        );
        workers.push(
            thread::Builder::new()
                .name("winc-codex-stderr".into())
                .spawn(move || {
                    // Drain diagnostics separately. Raw stderr can contain local data
                    // or secrets, so it is neither persisted nor sent to the UI.
                    let _ = io::copy(&mut stderr, &mut io::sink());
                })
                .map_err(|_| Failure::Start)?,
        );

        let mut client: Box<dyn WireClient> = if backend == Backend::Codex {
            let mut client = Client::new(root, &wire_out);
            client.send_request(
                0,
                request(
                    0,
                    "initialize",
                    json!({
                        "clientInfo": {"name": "winc", "title": "Winc", "version": "1"},
                    }),
                ),
                Reply::Initialize,
            )?;
            Box::new(client)
        } else {
            let client = crate::acp::AcpClient::new(root, &wire_out);
            client.initialize()?;
            Box::new(client)
        };
        loop {
            let mut events = Vec::new();
            let deadline = Instant::now() + BATCH_INTERVAL;
            for _ in 0..32 {
                match jobs.try_recv() {
                    Ok((id, cmd)) if client.ready() => client.command(id, cmd, &mut events)?,
                    Ok((id, _)) => events.push(Event::RequestFailed(id, Failure::Rejected(-32000))),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            let mut failure = None;
            for _ in 0..64 {
                match wire_in.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(Ok(value)) => client.receive(value, &mut events)?,
                    Ok(Err(error)) => {
                        failure = Some(error);
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        failure = Some(Failure::Exited);
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                }
                if Instant::now() >= deadline {
                    break;
                }
            }
            client.expire(&mut events)?;
            if publish(events).is_err() {
                return Ok(());
            }
            if let Some(error) = failure {
                return Err(error);
            }
        }
    })();
    drop(child);
    drop(wire_out);
    drop(wire_in);
    // The supervisor reaps the process and joins the pipe workers outside the event loop.
    for worker in workers {
        if cfg!(any(unix, windows)) || worker.is_finished() {
            let _ = worker.join();
        }
    }
    result
}

fn standalone_directory(root: &Path) -> Result<PathBuf, Failure> {
    let parent = root.parent().ok_or(Failure::Workspace)?;
    std::fs::create_dir_all(parent).map_err(|_| Failure::Workspace)?;
    let parent = winc_config::files::canonicalize(parent).map_err(|_| Failure::Workspace)?;
    let root = parent.join(root.file_name().ok_or(Failure::Workspace)?);
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(&root) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(Failure::Workspace),
    }
    let resolved = winc_config::files::canonicalize(&root).map_err(|_| Failure::Workspace)?;
    if resolved != root || !resolved.is_dir() {
        return Err(Failure::Workspace);
    }
    Ok(resolved)
}

fn acp_path(name: &str) -> Result<PathBuf, Failure> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let locations = std::env::split_paths(&path).filter(|path| path.is_absolute());
    #[cfg(target_os = "macos")]
    let locations = locations.chain(MACOS_BIN_DIRS.map(PathBuf::from));
    let extensions: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd"]
    } else {
        &[""]
    };
    locations
        .flat_map(|dir| {
            extensions
                .iter()
                .map(move |extension| dir.join(format!("{name}{extension}")))
        })
        .find(|path| path.is_file())
        .ok_or(Failure::ExecutableNotFound)
}

fn codex_path(configured: Option<PathBuf>) -> Result<PathBuf, Failure> {
    let name = if cfg!(windows) { "codex.exe" } else { "codex" };
    if let Some(configured) = configured {
        if !configured.is_absolute() {
            return Err(Failure::ExecutableNotFound);
        }
        return winc_config::files::canonicalize(configured)
            .map_err(|_| Failure::ExecutableNotFound);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let locations = std::env::split_paths(&path).filter(|path| path.is_absolute());
    #[cfg(target_os = "macos")]
    let locations = locations.chain(MACOS_BIN_DIRS.map(PathBuf::from));
    let from_path = locations
        .map(|dir| dir.join(name))
        .find(|path| path.is_file());
    #[cfg(windows)]
    let from_path = from_path.or_else(|| {
        let local_app_data = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        desktop_codex_path(&local_app_data)
    });
    from_path.ok_or(Failure::ExecutableNotFound)
}

/// The desktop app caches its CLI in versioned directories outside the user's PATH.
#[cfg(windows)]
fn desktop_codex_path(local_app_data: &Path) -> Option<PathBuf> {
    if !local_app_data.is_absolute() {
        return None;
    }
    std::fs::read_dir(local_app_data.join("OpenAI").join("Codex").join("bin"))
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let path = entry.path().join("codex.exe");
            let metadata = path.metadata().ok()?;
            metadata.is_file().then(|| (metadata.modified().ok(), path))
        })
        .max()
        .map(|(_, path)| path)
}

fn read_frame(pipe: &mut impl BufRead, line: &mut Vec<u8>) -> Result<Value, Failure> {
    line.clear();
    loop {
        let input = pipe.fill_buf().map_err(|_| Failure::Exited)?;
        if input.is_empty() {
            return Err(if line.is_empty() {
                Failure::Exited
            } else {
                Failure::Protocol
            });
        }
        let end = input.iter().position(|&b| b == b'\n');
        let count = end.map_or(input.len(), |pos| pos + 1);
        if line.len() + count > MAX_FRAME {
            return Err(Failure::Protocol);
        }
        line.extend_from_slice(&input[..count]);
        pipe.consume(count);
        if end.is_some() {
            return serde_json::from_slice(line).map_err(|_| Failure::Protocol);
        }
    }
}

pub(crate) trait WireClient {
    fn ready(&self) -> bool;
    fn command(
        &mut self,
        id: u64,
        command: Command,
        events: &mut Vec<Event>,
    ) -> Result<(), Failure>;
    fn receive(&mut self, value: Value, events: &mut Vec<Event>) -> Result<(), Failure>;
    fn expire(&mut self, events: &mut Vec<Event>) -> Result<(), Failure>;
}

impl WireClient for Client<'_> {
    fn ready(&self) -> bool {
        self.ready
    }
    fn command(
        &mut self,
        id: u64,
        command: Command,
        events: &mut Vec<Event>,
    ) -> Result<(), Failure> {
        self.command(id, command, events)
    }
    fn receive(&mut self, value: Value, events: &mut Vec<Event>) -> Result<(), Failure> {
        self.receive(value, events)
    }
    fn expire(&mut self, events: &mut Vec<Event>) -> Result<(), Failure> {
        self.expire(events)
    }
}

struct Client<'a> {
    root: PathBuf,
    wire: &'a SyncSender<Value>,
    requests: HashMap<u64, (Instant, Reply)>,
    protocol: Protocol,
    next_approval: u64,
    ready: bool,
}

impl<'a> Client<'a> {
    fn new(root: PathBuf, wire: &'a SyncSender<Value>) -> Self {
        Self {
            root,
            wire,
            requests: HashMap::new(),
            protocol: Protocol::default(),
            next_approval: 0,
            ready: false,
        }
    }

    fn write(&self, value: Value) -> Result<(), Failure> {
        self.wire.try_send(value).map_err(|_| Failure::Exited)
    }

    fn send_request(&mut self, id: u64, value: Value, reply: Reply) -> Result<(), Failure> {
        self.write(value)?;
        self.requests
            .insert(id, (Instant::now() + REQUEST_TIMEOUT, reply));
        Ok(())
    }

    fn command(&mut self, id: u64, cmd: Command, events: &mut Vec<Event>) -> Result<(), Failure> {
        if self.requests.len() >= MAX_PENDING {
            events.push(Event::RequestFailed(id, Failure::Rejected(-32000)));
            return Ok(());
        }
        let approval = match &cmd {
            Command::Approve { approval, .. } => Some(*approval),
            _ => None,
        };
        match self.protocol.command(id, cmd, &self.root) {
            Ok((message, Some(reply))) => self.send_request(id, message, reply)?,
            Ok((message, None)) => {
                self.write(message)?;
                if let Some(approval) = approval {
                    self.protocol.remove_approval(approval);
                    events.push(Event::ApprovalResolved(approval));
                }
                events.push(Event::Acknowledged(id));
            }
            Err(error) => events.push(Event::RequestFailed(id, error)),
        }
        Ok(())
    }

    fn receive(&mut self, mut value: Value, events: &mut Vec<Event>) -> Result<(), Failure> {
        if let Some(method) = value["method"].as_str() {
            if value["id"].is_string() || value["id"].as_i64().is_some() {
                let id = value["id"].clone();
                let local = self.next_approval;
                self.next_approval += 1;
                if let Some(reply) =
                    self.protocol
                        .server_request(local, id, method, &value["params"], events)
                {
                    self.write(reply)?;
                }
            } else {
                self.protocol.notification(method, &value["params"], events);
            }
            return Ok(());
        }

        let Some(id) = value["id"].as_u64() else {
            return Ok(());
        };
        let Some((_, reply)) = self.requests.remove(&id) else {
            return Ok(());
        };
        if let Some(code) = value["error"]["code"].as_i64() {
            if id < 2 {
                return Err(Failure::Rejected(code));
            }
            events.push(Event::RequestFailed(id, Failure::Rejected(code)));
            return Ok(());
        }
        let result = value["result"].take();
        match reply {
            Reply::Initialize if result.is_object() => {
                self.write(json!({"method": "initialized"}))?;
                self.send_request(
                    1,
                    request(1, "account/read", json!({"refreshToken": false})),
                    Reply::Account,
                )?;
            }
            Reply::Initialize => return Err(Failure::Protocol),
            Reply::VerifySession(thread) => {
                match self.protocol.verify_resume(id, thread, &result, &self.root) {
                    Ok(resume) => self.send_request(id, resume, Reply::Resume)?,
                    Err(error) => events.push(Event::RequestFailed(id, error)),
                }
            }
            Reply::Resume | Reply::ForkSession => {
                if let Some(session) = self.protocol.opened(&result, &self.root) {
                    self.send_request(id, request(id, "thread/turns/list", json!({
                        "threadId": session.id, "limit": 16, "sortDirection": "desc", "itemsView": "full",
                    })), Reply::Recent(session))?;
                } else {
                    events.push(Event::RequestFailed(id, Failure::Workspace));
                }
            }
            Reply::Account if !result["requiresOpenaiAuth"].is_boolean() => {
                return Err(Failure::Protocol);
            }
            reply => {
                if matches!(reply, Reply::Account) {
                    self.ready = true;
                    events.push(Event::Capabilities(Capabilities {
                        compact: true,
                        fork: true,
                        rename: true,
                        archive: true,
                        review: true,
                        plan_mode: true,
                    }));
                }
                events.push(
                    self.protocol
                        .reply(id, reply, &result, &self.root)
                        .unwrap_or(Event::RequestFailed(id, Failure::Protocol)),
                );
            }
        }
        Ok(())
    }

    fn expire(&mut self, events: &mut Vec<Event>) -> Result<(), Failure> {
        let now = Instant::now();
        for response in self.protocol.expire_approvals(now, events) {
            self.write(response)?;
        }
        let mut fatal = false;
        self.requests.retain(|&id, (deadline, reply)| {
            if now < *deadline {
                return true;
            }
            if id < 2 || matches!(reply, Reply::Send(_)) {
                // A lost start acknowledgement can leave an active writing
                // turn. Tear down this connection instead of resending.
                fatal = true;
            }
            events.push(Event::RequestFailed(id, Failure::Timeout));
            false
        });
        if fatal { Err(Failure::Timeout) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn desktop_discovery_skips_cache_directories_without_the_cli() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!(
            "winc-codex-discovery-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let bin = root.join("OpenAI").join("Codex").join("bin");
        let installed = bin.join("installed");
        std::fs::create_dir_all(&installed)?;
        std::fs::create_dir(bin.join("incomplete"))?;
        let executable = installed.join("codex.exe");
        std::fs::write(&executable, [])?;
        let found = desktop_codex_path(&root);
        std::fs::remove_dir_all(root)?;
        assert_eq!(found, Some(executable));
        Ok(())
    }

    #[test]
    fn reads_utf8_and_refuses_truncated_or_oversized_frames() {
        let mut scratch = Vec::new();
        let mut input = BufReader::with_capacity(5, "{\"text\":\"你好\"}\r\n{}".as_bytes());
        assert_eq!(
            read_frame(&mut input, &mut scratch).unwrap()["text"],
            "你好"
        );
        assert_eq!(read_frame(&mut input, &mut scratch), Err(Failure::Protocol));
        let oversized = vec![b' '; MAX_FRAME + 1];
        assert_eq!(
            read_frame(&mut &oversized[..], &mut scratch),
            Err(Failure::Protocol)
        );
    }
}
