//! Revert / undo workspace file changes and pre-turn checkpoints for the Agent panel (P0-1).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use winc_editor::format::Cancel;

use super::*;

const MAX_CHECKPOINT_FILE_BYTES: usize = 512 * 1024;
const MAX_CHECKPOINT_TOTAL_BYTES: usize = 4 * 1024 * 1024;
pub(super) const MAX_TURN_CHECKPOINTS: usize = 16;

/// Snapshot of pre-existing dirty/untracked files captured before an Agent turn modifies disk.
#[derive(Clone, Debug, Default)]
pub struct TurnCheckpoint {
    /// Original file bytes (`Some`), or `None` if the file did not exist on disk before the turn.
    pub(super) dirty_files: HashMap<PathBuf, Option<Vec<u8>>>,
    /// Pre-turn dirty files skipped due to size limits (must not be blindly reset to `HEAD`).
    pub(super) skipped: HashSet<PathBuf>,
}

impl App {
    /// Captures a lightweight checkpoint of pre-turn dirty/untracked files in the background.
    pub(super) fn capture_agent_checkpoint(&mut self, root: PathBuf, turn: TurnKey) {
        if winc_backend::is_remote(&root) {
            return;
        }
        let Some(repo) = winc_editor::git::find_root(&root) else {
            return;
        };
        let trusted_fp = self.state.trusted_repo(&repo);
        let Some(proxy) = self.link.proxy.clone() else {
            let git = self.git.tool.get();
            let checkpoint = capture_checkpoint_in_root(git.as_ref(), &root, &repo, trusted_fp);
            self.store_agent_checkpoint(root, turn, checkpoint);
            return;
        };
        let root_for_event = root.clone();
        self.spawn_git(UserEvent::Agent, move |tool| {
            let git = tool.ok();
            let checkpoint = capture_checkpoint_in_root(git.as_ref(), &root, &repo, trusted_fp);
            let _ = proxy.send_event(UserEvent::AgentCheckpoint(root_for_event, turn, checkpoint));
        });
    }

    /// Stores a completed pre-turn checkpoint in matching Agent conversations.
    pub(in crate::app) fn store_agent_checkpoint(
        &mut self,
        root: PathBuf,
        turn: TurnKey,
        checkpoint: TurnCheckpoint,
    ) {
        let store = |panel: &mut Panel| {
            if panel.root.as_deref() != Some(root.as_path()) {
                return;
            }
            if let Some(session) = panel.conversations.get_mut(&turn.session) {
                session.store_checkpoint(turn.clone(), checkpoint.clone());
            }
        };
        if let Some(panel) = &mut self.agent {
            store(panel);
        }
        if let Some(peer) = &mut self.agent_peer {
            store(peer);
        }
    }

    /// Reverts all recorded changes for the currently selected Agent session's active change turn.
    pub(super) fn agent_revert_all(&mut self) {
        let Some((paths, turn)) = self.agent.as_ref().and_then(|panel| {
            let session = panel.current()?;
            let paths = session.changes.keys().cloned().collect::<Vec<_>>();
            (!paths.is_empty()).then(|| (paths, session.change_turn.clone()))
        }) else {
            return;
        };
        self.agent_revert_files(paths, turn);
    }

    /// Reverts the requested project-local files to their pre-turn state (or `HEAD`).
    pub(super) fn agent_revert_files(&mut self, paths: Vec<PathBuf>, turn: Option<TurnKey>) {
        let Some(panel) = self.agent.as_ref() else {
            return;
        };
        if panel.busy() {
            self.flash(t!("agent-revert-busy"));
            return;
        }
        let Some(root) = panel.root.clone() else {
            return;
        };
        if winc_backend::is_remote(&root) {
            self.flash(t!("agent-remote"));
            return;
        }
        let valid: Vec<PathBuf> = paths
            .into_iter()
            .filter_map(|path| editor::project_path(&root, &path))
            .collect();
        if valid.is_empty() {
            return;
        }
        let checkpoint_turn = turn
            .clone()
            .or_else(|| panel.current().and_then(|s| s.change_turn.clone()));
        let checkpoint = checkpoint_turn.as_ref().and_then(|key| {
            panel
                .current()
                .and_then(|s| s.turn_checkpoints.get(key).cloned())
        });
        let trusted_fp = winc_editor::git::find_root(&root).and_then(|repo| self.state.trusted_repo(&repo));
        let backup = match stash_revert_backup(
            self.git.tool.get().as_ref(),
            &root,
            &valid,
            trusted_fp,
        ) {
            Ok(backup) => backup,
            Err(error) => {
                self.flash(t!("agent-revert-failed", error = error.as_str()));
                return;
            }
        };

        let trash = self.trash;
        let Some(proxy) = self.link.proxy.clone() else {
            let git = self.git.tool.get();
            let (reverted, failed) = revert_in_root(
                git.as_ref(),
                &root,
                &valid,
                trusted_fp,
                checkpoint.as_ref(),
                trash,
            );
            self.finish_agent_revert(root, turn, reverted, failed, backup);
            return;
        };
        let root_for_event = root.clone();
        self.spawn_git(UserEvent::Agent, move |tool| {
            let git = tool.ok();
            let (reverted, failed) = revert_in_root(
                git.as_ref(),
                &root,
                &valid,
                trusted_fp,
                checkpoint.as_ref(),
                trash,
            );
            let _ = proxy.send_event(UserEvent::AgentReverted(
                root_for_event,
                turn,
                reverted,
                failed,
                backup,
            ));
        });
    }

    /// Applies the result of a background Agent revert operation on the UI thread.
    pub(in crate::app) fn finish_agent_revert(
        &mut self,
        root: PathBuf,
        turn: Option<TurnKey>,
        reverted: Vec<PathBuf>,
        failed: Vec<String>,
        backup: Option<String>,
    ) {
        let drop_reverted = |panel: &mut Panel| {
            if panel.root.as_deref() != Some(root.as_path()) {
                return;
            }
            for session in panel.conversations.values_mut() {
                if turn.is_none() || session.change_turn.as_ref() == turn.as_ref() {
                    for path in &reverted {
                        session.changes.remove(path);
                    }
                }
                if let Some(target_turn) = turn.as_ref() {
                    if let Some(map) = session.turn_changes.get_mut(target_turn) {
                        for path in &reverted {
                            map.remove(path);
                        }
                        if map.is_empty() {
                            session.turn_changes.remove(target_turn);
                        }
                    }
                } else {
                    for map in session.turn_changes.values_mut() {
                        for path in &reverted {
                            map.remove(path);
                        }
                    }
                    session.turn_changes.retain(|_, map| !map.is_empty());
                }
            }
        };
        if let Some(panel) = &mut self.agent {
            drop_reverted(panel);
        }
        if let Some(peer) = &mut self.agent_peer {
            drop_reverted(peer);
        }

        if !reverted.is_empty() {
            self.sync_documents(|path| reverted.iter().any(|changed| changed == path));
            if self.git.root.is_some() {
                self.git_refresh();
            }
        }
        if !failed.is_empty() {
            let message = failed.join("; ");
            self.flash(t!("agent-revert-failed", error = message.as_str()));
        } else if !reverted.is_empty() {
            if let Some(stash) = backup {
                let stash = &stash[..stash.len().min(8)];
                self.flash(t!(
                    "agent-revert-done-stashed",
                    count = reverted.len(),
                    stash = stash
                ));
            } else {
                self.flash(t!("agent-revert-done", count = reverted.len()));
            }
        }
        self.request_redraw();
    }
}

fn capture_checkpoint_in_root(
    git: Option<&winc_editor::git::Git>,
    root: &Path,
    repo: &Path,
    trusted_fp: Option<u64>,
) -> TurnCheckpoint {
    let mut checkpoint = TurnCheckpoint::default();
    let dirty_paths = if let Some(git) = git.filter(|g| g.reaches(repo)) {
        if let Some(fp) = trusted_fp {
            git.trust(repo, fp);
        }
        let Ok(status) = git.status(repo, &Cancel::default()) else {
            return checkpoint;
        };
        status
            .entries
            .into_iter()
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.path)
            .collect::<Vec<_>>()
    } else {
        dirty_paths_with_git_cli(repo)
    };

    let mut total_bytes = 0usize;
    for raw_path in dirty_paths {
        let Some(path) = editor::project_path(root, &raw_path) else {
            continue;
        };
        if checkpoint.dirty_files.contains_key(&path) || checkpoint.skipped.contains(&path) {
            continue;
        }
        if !winc_backend::fs::exists(&path) {
            checkpoint.dirty_files.insert(path, None);
            continue;
        }
        if !winc_backend::fs::is_file(&path) {
            continue;
        }
        let Ok(bytes) = winc_backend::fs::read(&path) else {
            checkpoint.skipped.insert(path);
            continue;
        };
        if bytes.len() <= MAX_CHECKPOINT_FILE_BYTES
            && total_bytes.saturating_add(bytes.len()) <= MAX_CHECKPOINT_TOTAL_BYTES
        {
            total_bytes = total_bytes.saturating_add(bytes.len());
            checkpoint.dirty_files.insert(path, Some(bytes));
        } else {
            checkpoint.skipped.insert(path);
        }
    }
    checkpoint
}

#[allow(
    clippy::disallowed_methods,
    reason = "fallback local git status in tests without initialized Git tool"
)]
fn dirty_paths_with_git_cli(repo: &Path) -> Vec<PathBuf> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C")
        .arg(repo)
        .args(["status", "--porcelain=v1", "-z", "-uall"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let mut out_paths = Vec::new();
    let mut records = out.stdout.split(|&b| b == 0).peekable();
    while let Some(record) = records.next() {
        if record.len() < 4 {
            continue;
        }
        let x = record[0];
        let y = record[1];
        let path_bytes = &record[3..];
        let rel = String::from_utf8_lossy(path_bytes);
        out_paths.push(repo.join(rel.as_ref()));
        if (matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C'))
            && let Some(orig) = records.next()
            && !orig.is_empty()
        {
            let orig_rel = String::from_utf8_lossy(orig);
            out_paths.push(repo.join(orig_rel.as_ref()));
        }
    }
    out_paths
}

fn stash_revert_backup(
    git: Option<&winc_editor::git::Git>,
    root: &Path,
    paths: &[PathBuf],
    trusted_fp: Option<u64>,
) -> Result<Option<String>, String> {
    let Some(repo) = winc_editor::git::find_root(root) else {
        return Ok(None);
    };
    let git = git.filter(|git| git.reaches(&repo));
    if let (Some(git), Some(fingerprint)) = (git, trusted_fp) {
        git.trust(&repo, fingerprint);
    }
    let relative: Vec<String> = paths
        .iter()
        .filter_map(|path| path.strip_prefix(&repo).ok())
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .filter(|path| !path.is_empty())
        .collect();
    if relative.is_empty() {
        return Ok(None);
    }
    let before = stash_tip(git, &repo)?;
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let message = format!("winc-agent-revert-{seconds}");
    let mut args = vec![
        "stash".to_owned(),
        "push".to_owned(),
        "--include-untracked".to_owned(),
        "--message".to_owned(),
        message,
        "--".to_owned(),
    ];
    args.extend(relative);
    operate_git(git, &repo, &args)?;
    let Some(after) = stash_tip(git, &repo)? else {
        return Ok(None);
    };
    if before.as_deref() == Some(after.as_str()) {
        return Ok(None);
    }
    let short = &after[..after.len().min(8)];
    let apply = ["stash", "apply", "--index", after.as_str()];
    if let Err(error) = operate_git(git, &repo, &apply) {
        return Err(format!(
            "{}; {}",
            error,
            t!("agent-revert-backup-kept", stash = short)
        ));
    }
    Ok(Some(after))
}

fn stash_tip(git: Option<&winc_editor::git::Git>, repo: &Path) -> Result<Option<String>, String> {
    if let Some(git) = git {
        return Ok(git.stash_tip(repo));
    }
    let output = run_git(
        repo,
        &["rev-parse", "--verify", "--quiet", "refs/stash"],
    )?;
    if !output.status.success() {
        return Ok(None);
    }
    let tip = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok((!tip.is_empty()).then_some(tip))
}

fn operate_git(
    git: Option<&winc_editor::git::Git>,
    repo: &Path,
    args: &[impl AsRef<std::ffi::OsStr>],
) -> Result<String, String> {
    if let Some(git) = git {
        return git.operate(repo, args);
    }
    let output = run_git(repo, args)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
    }
    let error = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(if error.is_empty() {
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    } else {
        error
    })
}

#[allow(
    clippy::disallowed_methods,
    reason = "Git stash snapshots run in the background before destructive Agent reverts"
)]
fn run_git(
    repo: &Path,
    args: &[impl AsRef<std::ffi::OsStr>],
) -> Result<std::process::Output, String> {
    let mut command = std::process::Command::new("git");
    command.arg("-C").arg(repo).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.output().map_err(|error| error.to_string())
}

fn revert_in_root(
    git: Option<&winc_editor::git::Git>,
    root: &Path,
    paths: &[PathBuf],
    trusted_fp: Option<u64>,
    checkpoint: Option<&TurnCheckpoint>,
    trash: fn(&Path) -> std::io::Result<()>,
) -> (Vec<PathBuf>, Vec<String>) {
    let repo = winc_editor::git::find_root(root);
    let mut reverted = Vec::new();
    let mut failed = Vec::new();

    for path in paths {
        let Some(rel) = path.strip_prefix(root).ok() else {
            continue;
        };
        if let Some(entry) = checkpoint.and_then(|cp| cp.dirty_files.get(path)) {
            let restored = match entry {
                Some(bytes) => (|| -> Result<(), String> {
                    if let Some(parent) = path.parent() {
                        winc_backend::fs::create_dir_all(parent)
                            .map_err(|err| err.to_string())?;
                    }
                    winc_backend::fs::write(path, bytes).map_err(|err| err.to_string())
                })(),
                None => {
                    if winc_backend::fs::exists(path) {
                        trash(path).map_err(|err| err.to_string())
                    } else {
                        Ok(())
                    }
                }
            };
            match restored {
                Ok(()) => reverted.push(path.clone()),
                Err(err) => failed.push(format!("{}: {err}", rel.display())),
            }
            continue;
        }
        if checkpoint.is_some_and(|cp| cp.skipped.contains(path)) {
            failed.push(format!(
                "{}: {}",
                rel.display(),
                t!("agent-revert-snapshot-skipped")
            ));
            continue;
        }

        let Some(repo_root) = repo.as_deref() else {
            failed.push(format!(
                "{}: {}",
                rel.display(),
                t!("agent-revert-no-git")
            ));
            continue;
        };
        let repo_rel = path.strip_prefix(repo_root).unwrap_or(rel);
        let arg = repo_rel.to_string_lossy().replace('\\', "/");

        let restored = if let Some(git) = git.filter(|g| g.reaches(repo_root)) {
            if let Some(fp) = trusted_fp {
                git.trust(repo_root, fp);
            }
            restore_with_git_tool(git, repo_root, path, trash)
        } else {
            restore_with_git_cli(repo_root, &arg, path, trash)
        };

        match restored {
            Ok(()) => reverted.push(path.clone()),
            Err(err) => failed.push(format!("{}: {err}", rel.display())),
        }
    }
    (reverted, failed)
}

fn restore_with_git_tool(
    git: &winc_editor::git::Git,
    repo: &Path,
    abs_path: &Path,
    trash: fn(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    let status = git.status(repo, &Cancel::default())?;
    let Some(entry) = status.entries.iter().find(|entry| {
        entry.path == abs_path
            || (cfg!(windows)
                && entry
                    .path
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&abs_path.to_string_lossy()))
    }) else {
        // Not listed in git status (already clean at HEAD, or ignored untracked artifact).
        if status
            .ignored
            .iter()
            .any(|ignored| abs_path.starts_with(ignored))
            && winc_backend::fs::exists(abs_path)
        {
            return trash(abs_path).map_err(|err| err.to_string());
        }
        return Ok(());
    };
    if entry.untracked() {
        if !winc_backend::fs::exists(abs_path) {
            return Ok(());
        }
        return trash(abs_path).map_err(|err| err.to_string());
    }
    if entry.staged == Some(winc_editor::git::Change::Added) {
        git.rollback(repo, &[], std::slice::from_ref(&entry.path))?;
        if !winc_backend::fs::exists(abs_path) {
            return Ok(());
        }
        return trash(abs_path).map_err(|err| err.to_string());
    }
    let mut restore = vec![entry.path.clone()];
    if let Some(from) = &entry.from {
        restore.push(from.clone());
    }
    git.rollback(repo, &restore, &[])
}

#[allow(
    clippy::disallowed_methods,
    reason = "fallback local git restore in tests without initialized Git tool"
)]
fn restore_with_git_cli(
    repo: &Path,
    rel_arg: &str,
    abs_path: &Path,
    trash: fn(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    let run = |args: &[&str]| {
        let mut cmd = std::process::Command::new("git");
        cmd.arg("-C").arg(repo).args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.output()
    };

    let git_dir = run(&["rev-parse", "--git-dir"]).map_err(|err| err.to_string())?;
    if !git_dir.status.success() {
        let err = String::from_utf8_lossy(&git_dir.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            t!("agent-revert-no-git").into()
        } else {
            err
        });
    }

    let head_spec = format!("HEAD:{rel_arg}");
    let in_head = run(&["cat-file", "-e", &head_spec]).map_err(|err| err.to_string())?;
    if in_head.status.success() {
        let out = run(&["restore", "--source=HEAD", "--staged", "--worktree", "--", rel_arg])
            .map_err(|err| err.to_string())?;
        if out.status.success() {
            return Ok(());
        }
        let fallback = run(&["checkout", "HEAD", "--", rel_arg]).map_err(|err| err.to_string())?;
        if fallback.status.success() {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&fallback.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            String::from_utf8_lossy(&out.stderr).trim().to_owned()
        } else {
            err
        });
    }

    // Not present in HEAD: verify status command also works before trashing untracked/newly-added file.
    let status = run(&["status", "--porcelain=v1", "--", rel_arg]).map_err(|err| err.to_string())?;
    if !status.status.success() {
        return Err(String::from_utf8_lossy(&status.stderr).trim().to_owned());
    }
    let _ = run(&["rm", "--cached", "-f", "--", rel_arg]);
    if !winc_backend::fs::exists(abs_path) {
        return Ok(());
    }
    trash(abs_path).map_err(|err| err.to_string())
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "unit tests set up temporary local files and git repos"
)]
mod tests {
    use super::*;

    fn test_temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("winc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn remove_test_file(path: &Path) -> std::io::Result<()> {
        std::fs::remove_file(path)
    }

    #[test]
    fn restore_with_git_cli_refuses_to_trash_in_non_git_directory() {
        let dir = test_temp_dir("revert-non-git");
        let file = dir.join("important.txt");
        std::fs::write(&file, "keep\n").unwrap();

        fn panic_trash(_path: &Path) -> std::io::Result<()> {
            panic!("trash must not be called in a non-git directory");
        }

        let result = restore_with_git_cli(&dir, "important.txt", &file, panic_trash);
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_with_git_cli_restores_tracked_and_trashes_untracked() {
        let repo = test_temp_dir("revert-git-cli");
        let run_git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
        };
        let Ok(init) = run_git(&["init", "-b", "main"]) else {
            let _ = std::fs::remove_dir_all(&repo);
            return;
        };
        if !init.status.success() {
            let _ = std::fs::remove_dir_all(&repo);
            return;
        }
        let _ = run_git(&["config", "user.email", "test@example.com"]);
        let _ = run_git(&["config", "user.name", "Test"]);
        let _ = run_git(&["config", "core.autocrlf", "false"]);
        let tracked = repo.join("tracked.txt");
        std::fs::write(&tracked, "v0\n").unwrap();
        let _ = run_git(&["add", "tracked.txt"]);
        let commit = run_git(&["commit", "-m", "init"]).unwrap();
        assert!(commit.status.success());

        std::fs::write(&tracked, "v1\n").unwrap();
        let extra = repo.join("extra.txt");
        std::fs::write(&extra, "extra\n").unwrap();

        assert!(restore_with_git_cli(&repo, "tracked.txt", &tracked, remove_test_file).is_ok());
        assert_eq!(std::fs::read_to_string(&tracked).unwrap(), "v0\n");

        assert!(restore_with_git_cli(&repo, "extra.txt", &extra, remove_test_file).is_ok());
        assert!(!extra.exists());

        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn revert_in_root_uses_checkpoint_and_skips_oversized_dirty_files() {
        let root = test_temp_dir("revert-checkpoint");
        let dirty = root.join("dirty.txt");
        let absent = root.join("absent.txt");
        let skipped = root.join("huge.bin");
        std::fs::write(&dirty, "after\n").unwrap();
        std::fs::write(&absent, "created\n").unwrap();
        std::fs::write(&skipped, "big-dirty\n").unwrap();

        let mut cp = TurnCheckpoint::default();
        cp.dirty_files
            .insert(dirty.clone(), Some(b"before\n".to_vec()));
        cp.dirty_files.insert(absent.clone(), None);
        cp.skipped.insert(skipped.clone());

        let (reverted, failed) = revert_in_root(
            None,
            &root,
            &[dirty.clone(), absent.clone(), skipped.clone()],
            None,
            Some(&cp),
            remove_test_file,
        );
        assert_eq!(reverted, vec![dirty.clone(), absent.clone()]);
        assert_eq!(failed.len(), 1);
        assert!(failed[0].contains("huge.bin"));
        assert_eq!(std::fs::read_to_string(&dirty).unwrap(), "before\n");
        assert!(!absent.exists());
        assert_eq!(std::fs::read_to_string(&skipped).unwrap(), "big-dirty\n");

        let _ = std::fs::remove_dir_all(&root);
    }
}
