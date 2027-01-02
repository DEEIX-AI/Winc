import React, { useMemo, useState } from "react";
import {
  IconBranch,
  IconCheck,
  IconChevron,
  IconFolder,
  IconRemote,
  IconSearch,
  IconTag,
} from "../../icons/Icons";
import { useGitStore } from "../../stores/gitStore";
import { usePrefsStore } from "../../stores/prefsStore";
import type { GitBranch } from "../../types";
import { useMenuStore } from "../layout/ContextMenu";
import { t } from "../../i18n/strings";

interface TreeNode {
  name: string;
  fullPath: string;
  isFolder: boolean;
  children: Map<string, TreeNode>;
  branch?: GitBranch;
  tag?: string;
}

function buildRefTree(items: { key: string; branch?: GitBranch; tag?: string }[]): TreeNode {
  const root: TreeNode = { name: "", fullPath: "", isFolder: true, children: new Map() };
  for (const item of items) {
    const parts = item.key.split("/");
    let cur = root;
    let pathAcc = "";
    for (let i = 0; i < parts.length; i++) {
      const part = parts[i];
      pathAcc = pathAcc ? `${pathAcc}/${part}` : part;
      const isLast = i === parts.length - 1;
      if (isLast) {
        cur.children.set(`leaf:${item.key}`, {
          name: part,
          fullPath: item.key,
          isFolder: false,
          children: new Map(),
          branch: item.branch,
          tag: item.tag,
        });
      } else {
        const folderKey = `dir:${pathAcc}`;
        let next = cur.children.get(folderKey);
        if (!next) {
          next = {
            name: part,
            fullPath: pathAcc,
            isFolder: true,
            children: new Map(),
          };
          cur.children.set(folderKey, next);
        }
        cur = next;
      }
    }
  }
  return root;
}

export const BranchTree: React.FC<{
  width: number;
  expandedGroups: Record<string, boolean>;
  setExpandedGroups: React.Dispatch<React.SetStateAction<Record<string, boolean>>>;
}> = ({ width, expandedGroups, setExpandedGroups }) => {
  const { branches, query, setQuery, runAction } = useGitStore();
  const locale = usePrefsStore((s) => s.prefs.locale);
  const showMenu = useMenuStore((s) => s.show);
  const [filter, setFilter] = useState("");
  const [openFolders, setOpenFolders] = useState<Set<string>>(new Set());

  const filterLower = filter.trim().toLowerCase();
  const localBranches = useMemo(
    () =>
      (branches?.branches ?? []).filter(
        (b) => !b.remote && (!filterLower || b.name.toLowerCase().includes(filterLower)),
      ),
    [branches?.branches, filterLower],
  );
  const remoteBranches = useMemo(
    () =>
      (branches?.branches ?? []).filter(
        (b) => b.remote && (!filterLower || b.name.toLowerCase().includes(filterLower)),
      ),
    [branches?.branches, filterLower],
  );
  const tags = useMemo(
    () =>
      (branches?.tags ?? []).filter(
        (tag) => !filterLower || tag.toLowerCase().includes(filterLower),
      ),
    [branches?.tags, filterLower],
  );

  const localTree = useMemo(
    () => buildRefTree(localBranches.map((b) => ({ key: b.name, branch: b }))),
    [localBranches],
  );
  const remoteTree = useMemo(
    () => buildRefTree(remoteBranches.map((b) => ({ key: b.name, branch: b }))),
    [remoteBranches],
  );

  const toggleFolder = (key: string) => {
    const next = new Set(openFolders);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    setOpenFolders(next);
  };

  const selectedBranches = query.branches ?? [];

  const openBranchMenu = (e: React.MouseEvent, branch: GitBranch) => {
    e.preventDefault();
    e.stopPropagation();
    showMenu(e.clientX, e.clientY, [
      { label: `筛选「${branch.name}」`, onClick: () => void setQuery({ branches: [branch.name] }) },
      { separator: true },
      ...(!branch.current
        ? [{ label: "签出", onClick: () => void runAction("/api/git/checkout", { name: branch.name }) }]
        : []),
      {
        label: "基于此分支新建分支…",
        onClick: () => {
          const name = window.prompt(`基于「${branch.name}」新建分支名：`);
          if (name?.trim()) void runAction("/api/git/branch", { name: name.trim(), base: branch.name });
        },
      },
      ...(!branch.current
        ? [
            { label: "合并到当前分支", onClick: () => void runAction("/api/git/merge", { name: branch.name }) },
            { label: "变基当前分支到此", onClick: () => void runAction("/api/git/rebase", { name: branch.name }) },
          ]
        : []),
      ...(!branch.remote && !branch.current
        ? [
            { separator: true },
            {
              label: "删除分支",
              danger: true,
              onClick: () => {
                if (window.confirm(`确定删除分支「${branch.name}」？`)) {
                  void runAction("/api/git/branch", { name: branch.name, force: false }, "DELETE");
                }
              },
            },
          ]
        : []),
    ]);
  };

  const renderTree = (node: TreeNode, scope: string, depth: number): React.ReactNode => {
    const children = [...node.children.values()].sort((a, b) => {
      if (a.isFolder !== b.isFolder) return a.isFolder ? -1 : 1;
      if (a.branch?.current) return -1;
      if (b.branch?.current) return 1;
      return a.name.localeCompare(b.name);
    });
    return children.map((child) => {
      const fkey = `${scope}:${child.fullPath}`;
      if (child.isFolder) {
        const isOpen = filterLower.length > 0 || openFolders.has(fkey);
        return (
          <React.Fragment key={fkey}>
            <div
              className="git-branch-row"
              style={{ paddingLeft: 8 + depth * 14 }}
              onClick={() => toggleFolder(fkey)}
            >
              <IconChevron size={11} dir={isOpen ? "down" : "right"} color="var(--text-dim)" />
              <IconFolder size={13} open={isOpen} color="var(--text-muted)" />
              <span className="git-branch-name" style={{ color: "var(--text-muted)" }}>
                {child.name}
              </span>
            </div>
            {isOpen && renderTree(child, scope, depth + 1)}
          </React.Fragment>
        );
      }
      const br = child.branch!;
      const selected = selectedBranches.includes(br.name);
      return (
        <div
          key={fkey}
          className={`git-branch-row${br.current ? " current" : ""}${selected ? " selected" : ""}`}
          style={{ paddingLeft: 10 + depth * 14 }}
          onClick={() =>
            void setQuery({ branches: selected ? [] : [br.name] })
          }
          onDoubleClick={() => {
            if (!br.current) void runAction("/api/git/checkout", { name: br.name });
          }}
          onContextMenu={(e) => openBranchMenu(e, br)}
          title={br.name}
        >
          <span style={{ width: 14, display: "inline-flex", justifyContent: "center", flex: "none" }}>
            {br.current ? (
              <IconCheck size={12} color="var(--accent)" />
            ) : br.remote ? (
              <IconRemote size={12} color="var(--text-dim)" />
            ) : (
              <IconBranch size={12} color="var(--text-dim)" />
            )}
          </span>
          <span className="git-branch-name">{child.name}</span>
        </div>
      );
    });
  };

  const localOpen = expandedGroups.local ?? true;
  const remoteOpen = expandedGroups.remote ?? false;
  const tagsOpen = expandedGroups.tags ?? false;

  return (
    <div className="git-branches-col" style={{ width }}>
      <div className="git-col-header">
        <div className="git-search-box">
          <IconSearch size={12} color="var(--text-dim)" />
          <input
            placeholder={t(locale, "branchOrTag")}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
        </div>
      </div>

      <div className="git-branches-scroll">
        {/* Local */}
        <div
          className="git-branch-row"
          style={{ paddingLeft: 6, color: "var(--text-muted)" }}
          onClick={() => setExpandedGroups((g) => ({ ...g, local: !localOpen }))}
        >
          <IconChevron size={11} dir={localOpen ? "down" : "right"} color="var(--text-dim)" />
          <IconBranch size={12} color="var(--text-muted)" />
          <span className="git-branch-name">{t(locale, "local")}</span>
          <span className="count-pill">{localBranches.length}</span>
        </div>
        {localOpen && renderTree(localTree, "local", 1)}

        {/* Remote */}
        <div
          className="git-branch-row"
          style={{ paddingLeft: 6, color: "var(--text-muted)", marginTop: 2 }}
          onClick={() => setExpandedGroups((g) => ({ ...g, remote: !remoteOpen }))}
        >
          <IconChevron size={11} dir={remoteOpen ? "down" : "right"} color="var(--text-dim)" />
          <IconRemote size={12} color="var(--text-muted)" />
          <span className="git-branch-name">{t(locale, "remote")}</span>
          <span className="count-pill">{remoteBranches.length}</span>
        </div>
        {remoteOpen && renderTree(remoteTree, "remote", 1)}

        {/* Tags */}
        <div
          className="git-branch-row"
          style={{ paddingLeft: 6, color: "var(--text-muted)", marginTop: 2 }}
          onClick={() => setExpandedGroups((g) => ({ ...g, tags: !tagsOpen }))}
        >
          <IconChevron size={11} dir={tagsOpen ? "down" : "right"} color="var(--text-dim)" />
          <IconTag size={12} color="var(--text-muted)" />
          <span className="git-branch-name">{t(locale, "tags")}</span>
          <span className="count-pill">{tags.length}</span>
        </div>
        {tagsOpen &&
          tags.map((tag) => {
            const selected = selectedBranches.includes(tag);
            return (
              <div
                key={`tag-${tag}`}
                className={`git-branch-row${selected ? " selected" : ""}`}
                style={{ paddingLeft: 24 }}
                onClick={() => void setQuery({ branches: selected ? [] : [tag] })}
              >
                <IconTag size={12} color="var(--warning)" />
                <span className="git-branch-name">{tag}</span>
              </div>
            );
          })}
      </div>
    </div>
  );
};
