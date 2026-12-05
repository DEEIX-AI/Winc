//! 分支操作的测试：提交视图「⋯」里的拉取、被占用的分支不能签出到新工作树。

use super::*;

impl App {
    /// 测试用：在 `root` 里做完了「拉取」，收下结果。
    #[cfg(unix)] // 只有 Unix 上的 Git 测试用到
    pub(in crate::app) fn pulled_in(&mut self, root: &Path) {
        let what = "拉取".to_owned();
        // 换目录之前起的操作：编号比后来起的都小。
        let _ = self.git.branch.results.0.send(Done {
            id: 0,
            root: Some(root.into()),
            what,
            result: Ok((String::new(), Then::Nothing)),
        });
        self.poll_branch_ops();
    }
}

fn branch(name: &str, remote: bool, current: bool, upstream: Option<&str>) -> Branch {
    Branch {
        name: name.to_owned(),
        remote,
        current,
        upstream: upstream.map(str::to_owned),
        gone: false,
        oid: String::new(),
        time: 0,
        local: String::new(),
        ahead: 0,
        behind: 0,
    }
}

#[test]
fn branches_held_by_another_worktree_cannot_go_into_a_new_one() {
    use MenuCommand::GitBranch;
    let branches = [
        branch("main", false, true, None),
        branch("dev", false, false, None),
        branch("feat", false, false, None),
        branch("origin/feat", true, false, None),
        branch("origin/main", true, false, None),
        branch("gone", false, false, None),
    ];
    let items: Vec<MenuEntry> = (0..branches.len())
        .flat_map(|i| branch_ops(i, &branches, &["feat"], &["gone"], false, true))
        .collect();
    // 当前分支、被占用的（远程分支看同名的本地分支，`origin/main` 在 `main` 上）没有「在新
    // 工作树中签出」。
    // 被目录已不在的工作树占着：签出、删除都灰掉（git 不让），要先清理。
    for op in [BranchOp::Checkout, BranchOp::Delete] {
        assert!(items.contains(&MenuEntry::Item(GitBranch(op, 5), false)));
    }
    let offered: Vec<usize> = items
        .iter()
        .filter_map(|e| match e {
            MenuEntry::Item(GitBranch(BranchOp::NewWorktree, i), true) => Some(*i),
            _ => None,
        })
        .collect();
    assert_eq!(offered, [1]);
}

#[test]
fn update_and_push_menu_rules() {
    use MenuCommand::GitBranch;
    let flags = |b: Branch, held: &[&str], busy: bool, remotes: bool| {
        let entries = branch_ops(0, &[b], held, &[], busy, remotes);
        let find = |op| {
            entries.iter().find_map(|e| match e {
                MenuEntry::Item(GitBranch(o, _), on) if *o == op => Some(*on),
                _ => None,
            })
        };
        (find(BranchOp::Update), find(BranchOp::Push))
    };
    let tracked = branch("dev", false, false, Some("origin/dev"));
    let mut gone = branch("old", false, false, Some("origin/old"));
    gone.gone = true;
    // 有跟踪（含上游已删）可拉可推；无上游/被占用只可推；忙都灰；远程不显示；无远程不显示拉。
    assert_eq!(
        flags(tracked.clone(), &[], false, true),
        (Some(true), Some(true))
    );
    assert_eq!(flags(gone, &[], false, true), (Some(true), Some(true)));
    assert_eq!(
        flags(branch("topic", false, false, None), &[], false, true),
        (Some(false), Some(true))
    );
    assert_eq!(
        flags(tracked.clone(), &["dev"], false, true),
        (Some(false), Some(true))
    );
    assert_eq!(flags(tracked, &[], true, true), (Some(false), Some(false)));
    assert_eq!(
        flags(branch("origin/dev", true, false, None), &[], false, true),
        (None, None)
    );
    assert_eq!(
        flags(branch("topic", false, false, None), &[], false, false),
        (None, Some(true))
    );
}

#[test]
fn split_upstream_picks_the_longest_remote_prefix() {
    let remotes = ["origin".into(), "my/fork".into()];
    assert_eq!(
        split_upstream("my/fork/feat", &remotes),
        Some(("my/fork", "feat"))
    );
    assert_eq!(
        split_upstream("origin/dev", &remotes),
        Some(("origin", "dev"))
    );
    assert_eq!(split_upstream("other/dev", &remotes), None);
}
