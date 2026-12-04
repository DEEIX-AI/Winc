//! 提交前用修复和格式化工具处理要提交的文件。
//!
//! 仅处理整文件提交的内容。勾选式下先保存打开的目标文件；暂存视图中，
//! 有未保存修改或工作区与暂存区不同的文件照原样提交。尚未获准运行的项目工具会跳过。

use ropey::Rope;
use winc_core::LineEnding;
use winc_editor::format::{Cancel as FormatCancel, FormatError, Job, Survey};
use winc_editor::git::Change;

use super::*;
use crate::app::NoticeKind;
use crate::app::editor::format::CommitTool;

impl App {
    /// 检查尚未完成时在后台处理，提交等结果出来再继续。
    pub(super) fn prepare_files_first(&mut self) -> bool {
        let prepared = self.git.commit.prepared_files;
        if prepared.is_none() && self.state.commit_fix && self.prepare_fix_first() {
            return true;
        }
        prepared != Some(Task::Format)
            && self.state.commit_reformat
            && self.prepare_commit_files(Task::Format)
    }

    /// 返回文件检查可以处理的整文件及其所在的仓库。
    pub(super) fn commit_prepare_paths(&self, task: Task) -> Vec<(PathBuf, PathBuf)> {
        let Some(status) = self.git.status.as_ref() else {
            return Vec::new();
        };
        let whole = |entry: &Entry| {
            let gone = [entry.staged, entry.unstaged].contains(&Some(Change::Deleted));
            !gone && !entry.is_dir && !entry.conflicted()
        };
        let paths: Vec<PathBuf> = if self.git.commit.staging() {
            let staged = status.entries.iter().filter(|e| e.staged.is_some());
            staged
                .filter(|e| e.unstaged.is_none() && whole(e))
                .map(|e| e.path.clone())
                .collect()
        } else {
            let commit = &self.git.commit;
            let picked = commit.picked_entries(status);
            picked
                .filter(|e| whole(e) && !commit.skips_hunks(e))
                .map(|e| e.path.clone())
                .collect()
        };
        // 一并提交的其他仓库也要处理，暂存视图中把修改写回各自的暂存区。
        let Some(root) = self.git.root.clone() else {
            return Vec::new();
        };
        let mut targets: Vec<(PathBuf, PathBuf)> =
            paths.into_iter().map(|p| (p, root.clone())).collect();
        if task == Task::Format || status.operation.is_none() {
            targets.extend(self.other_prepare_paths());
        }
        targets
    }

    pub(super) fn prepare_commit_files(&mut self, task: Task) -> bool {
        let staging = self.git.commit.staging();
        let mut targets = self.commit_prepare_paths(task);
        if staging {
            // 不保存也不整理有未保存修改的文件：保存后重新暂存会把没有暂存的修改带进提交。
            let dirty: Vec<&Path> = (self.editor.documents.iter())
                .filter(|d| d.is_dirty())
                .filter_map(|d| d.path.as_deref())
                .collect();
            targets.retain(|(p, _)| !dirty.contains(&self.editor.document_path(p).as_path()));
        } else {
            let paths: Vec<PathBuf> = targets.iter().map(|(p, _)| p.clone()).collect();
            if !self.save_dirty_documents(&paths) {
                return task == Task::Fix;
            }
        }
        let project = self.project_format();
        let tools: Vec<(PathBuf, PathBuf, CommitTool)> = (targets.into_iter())
            .filter_map(|(path, repo)| {
                let tool = self.commit_tool(task, &path, project.as_ref())?;
                Some((path, repo, tool))
            })
            .collect();
        if tools.is_empty() {
            return false;
        }
        if task == Task::Fix {
            self.remember_fix_scope();
        }
        let formatter = self.format.formatter.clone();
        let sender = self.git.commit.results.0.clone();
        // 后台逐级检查项目中的文件来选择工具，并用开始时的状态核对用户是否授权。
        let workspace = self.editor.root().map(Path::to_path_buf);
        let state = self.state.clone();
        self.git.commit.busy = true;
        self.run_git_job(move |git, root| {
            let mut changed: Vec<(PathBuf, PathBuf)> = Vec::new();
            let mut done = 0;
            let mut failed = Vec::new();
            // 各文件共用一次查询：同一级目录中的同一个文件只检查一次。
            let mut survey = Survey::default();
            for (path, repo, tool) in tools {
                // 状态可能已经过时：磁盘上的内容此刻与暂存区不同的文件照原样提交。
                let matches = || (git.as_ref()).is_ok_and(|git| git.matches_index(&repo, &path));
                if staging && !matches() {
                    continue;
                }
                let (plan, timeout) =
                    match tool.plan(&mut survey, &path, workspace.as_deref(), &state) {
                        Ok(Some(plan)) => plan,
                        Ok(None) | Err(FormatError::Unavailable(_) | FormatError::Unset(_)) => {
                            continue;
                        }
                        Err(_) => {
                            if task == Task::Fix {
                                failed.push(path);
                            }
                            continue;
                        }
                    };
                if task == Task::Fix
                    && winc_backend::fs::symlink_metadata(&path).is_ok_and(|meta| !meta.is_file())
                {
                    continue;
                }
                let Ok(bytes) = winc_backend::fs::read(&path) else {
                    if task == Task::Fix {
                        failed.push(path);
                    }
                    continue;
                };
                let Ok(text) = String::from_utf8(bytes) else {
                    continue;
                };
                let mut rope = Rope::from_str(&text);
                let line_ending = LineEnding::detect(&rope);
                let job = Job {
                    plan,
                    text: rope.clone(),
                    line_ending,
                    timeout,
                };
                let Ok(formatted) = formatter.run(job, &FormatCancel::default()) else {
                    failed.push(path);
                    continue;
                };
                if formatted.changes.is_empty() {
                    continue;
                }
                for change in &formatted.changes {
                    change.apply(&mut rope);
                }
                let fixed = rope.to_string();
                if task == Task::Fix {
                    // 工具运行期间可能又改过文件或暂存区，保留这些改动并报告结果未能应用。
                    let same =
                        winc_backend::fs::read(&path).is_ok_and(|bytes| bytes == text.as_bytes());
                    let same_file =
                        winc_backend::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file());
                    if !same || !same_file || (staging && !matches()) {
                        failed.push(path);
                        continue;
                    }
                    let options = winc_backend::fs::SaveOptions::default();
                    let saved = winc_backend::fs::save(&path, &options, |out| {
                        out.write_all(fixed.as_bytes())
                    });
                    if saved.is_err()
                        || (staging
                            && !git.as_ref().is_ok_and(|git| {
                                git.stage(&repo, std::slice::from_ref(&path)).is_ok()
                            }))
                    {
                        failed.push(path);
                    }
                    continue;
                }
                if winc_backend::fs::write(&path, &fixed).is_err() {
                    failed.push(path);
                } else if !staging {
                    done += 1;
                } else {
                    changed.push((path, repo));
                }
            }
            // 暂存区视图提交的是暂存区：格式化过的文件在各自的仓库里重新暂存。
            if staging && let Ok(git) = git {
                let mut repos: Vec<&PathBuf> = changed.iter().map(|(_, r)| r).collect();
                repos.sort();
                repos.dedup();
                for repo in repos {
                    let files: Vec<PathBuf> = (changed.iter())
                        .filter(|(_, r)| r == repo)
                        .map(|(p, _)| p.clone())
                        .collect();
                    // 没能重新暂存：整理过的内容留在工作区，提交的仍是原来暂存的。
                    if git.stage(repo, &files).is_err() {
                        failed.extend(files);
                    } else {
                        done += files.len();
                    }
                }
            }
            let _ = sender.send(Outcome::PreparedFiles(
                task,
                done,
                failed,
                root.to_path_buf(),
            ));
        });
        true
    }

    /// 修复失败时等用户确认，格式化失败时沿用原来的提示并继续。
    pub(super) fn commit_files_prepared(
        &mut self,
        task: Task,
        count: usize,
        failed: Vec<PathBuf>,
        root: &Path,
    ) {
        if self.git.root.as_deref() != Some(root) {
            return;
        }
        self.git.commit.busy = false;
        if task == Task::Fix && !self.commit_fix_scope_valid() {
            self.git.commit.drop_push_intent();
            return;
        }
        if task == Task::Fix && !failed.is_empty() {
            self.show_commit_fix_failures(root.to_path_buf(), failed.into(), 0);
            return;
        }
        if task == Task::Format {
            if !failed.is_empty() {
                let message = t!("git-commit-reformat-failed", count = failed.len());
                self.notify(NoticeKind::Warning, message);
            } else if count > 0 {
                let message = t!("git-commit-reformatted", count = count);
                self.notify(NoticeKind::Done, message);
            }
        }
        self.git.commit.prepared_files = Some(task);
        self.git_commit_resumed();
    }

    /// 打开或关闭提交前格式化（提交按钮的菜单）。
    pub(super) fn toggle_reformat(&mut self) {
        self.update_state(move |state| state.commit_reformat = !state.commit_reformat);
    }
}
