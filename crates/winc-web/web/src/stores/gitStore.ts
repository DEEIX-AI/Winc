import { create } from "zustand";
import { api, apiMessage } from "../api/client";
import type {
  GitBranchesResponse,
  GitCommitDetailsResponse,
  GitCommitDto,
  GitLogQuery,
  GitLogResponse,
  GitRepoInfo,
  GitStatusResponse,
} from "../types";
import { useWorkspaceStore } from "./workspaceStore";

interface GitStore {
  repos: GitRepoInfo[];
  activeRepo: string;
  isRepo: boolean;
  status: GitStatusResponse | null;
  branches: GitBranchesResponse | null;
  authors: string[];
  paths: string[];
  commits: GitCommitDto[];
  complete: boolean;
  hasMore: boolean;
  graphless: boolean;
  repoName: string;
  loadingLog: boolean;
  refreshing: boolean;
  query: GitLogQuery;
  selectedOid: string | null;
  details: GitCommitDetailsResponse | null;
  loadingDetails: boolean;
  fileHistoryPath: string | null;
  fileHistoryTabs: string[];
  maximized: boolean;
  reset: () => void;
  refreshAll: (hostId?: string) => Promise<void>;
  refreshStatus: (hostId?: string) => Promise<void>;
  loadBranches: (hostId?: string) => Promise<void>;
  loadFilters: (hostId?: string) => Promise<void>;
  loadLog: (resetList: boolean, overrideQuery?: Partial<GitLogQuery>) => Promise<void>;
  selectCommit: (oid: string | null) => Promise<void>;
  setQuery: (patch: Partial<GitLogQuery>) => Promise<void>;
  clearFilters: () => Promise<void>;
  openFileHistory: (relPath: string | null) => Promise<void>;
  closeFileHistoryTab: (relPath: string) => Promise<void>;
  setMaximized: (max: boolean) => void;
  runAction: (path: string, body: Record<string, unknown>, method?: string) => Promise<boolean>;
}

const DEFAULT_QUERY: GitLogQuery = {
  text: "",
  branches: [],
  branchScope: "all",
  authors: [],
  paths: [],
  firstParent: false,
  pinTrunk: true,
};

let logSeq = 0;

export const useGitStore = create<GitStore>((set, get) => ({
  repos: [],
  activeRepo: "",
  isRepo: false,
  status: null,
  branches: null,
  authors: [],
  paths: [],
  commits: [],
  complete: false,
  hasMore: false,
  graphless: false,
  repoName: "",
  loadingLog: false,
  refreshing: false,
  query: { ...DEFAULT_QUERY },
  selectedOid: null,
  details: null,
  loadingDetails: false,
  fileHistoryPath: null,
  fileHistoryTabs: [],
  maximized: false,
  reset: () =>
    set({
      repos: [],
      activeRepo: "",
      isRepo: false,
      status: null,
      branches: null,
      authors: [],
      paths: [],
      commits: [],
      complete: false,
      hasMore: false,
      graphless: false,
      repoName: "",
      selectedOid: null,
      details: null,
      fileHistoryPath: null,
      fileHistoryTabs: [],
    }),
  refreshAll: async (hostIdArg) => {
    const hostId = hostIdArg ?? useWorkspaceStore.getState().activeHostId;
    if (!hostId) return;
    set({ refreshing: true });
    try {
      const resp = await api<{ repos: GitRepoInfo[] }>(`/api/git/repos?host=${encodeURIComponent(hostId)}`);
      if (resp.repos.length === 0) {
        set({ repos: [], isRepo: false, status: null, branches: null, commits: [], details: null, refreshing: false });
        return;
      }
      const activeRepo = resp.repos.some((r) => r.rel === get().activeRepo)
        ? get().activeRepo
        : resp.repos[0].rel;
      set({ repos: resp.repos, activeRepo, isRepo: true, repoName: resp.repos.find((r) => r.rel === activeRepo)?.name ?? "" });
      await Promise.all([
        get().refreshStatus(hostId),
        get().loadBranches(hostId),
        get().loadLog(true),
      ]);
      void get().loadFilters(hostId);
    } catch {
      set({ isRepo: false, status: null });
    } finally {
      set({ refreshing: false });
    }
  },
  refreshStatus: async (hostIdArg) => {
    const hostId = hostIdArg ?? useWorkspaceStore.getState().activeHostId;
    if (!hostId || !get().isRepo) return;
    try {
      const q = new URLSearchParams({ host: hostId });
      if (get().activeRepo) q.set("repo", get().activeRepo);
      const status = await api<GitStatusResponse>(`/api/git/status?${q.toString()}`);
      set({ status });
    } catch {
      // ignore transient error
    }
  },
  loadBranches: async (hostIdArg) => {
    const hostId = hostIdArg ?? useWorkspaceStore.getState().activeHostId;
    if (!hostId || !get().isRepo) return;
    try {
      const q = new URLSearchParams({ host: hostId });
      if (get().activeRepo) q.set("repo", get().activeRepo);
      const branches = await api<GitBranchesResponse>(`/api/git/branches?${q.toString()}`);
      set({ branches });
    } catch {
      // ignore
    }
  },
  loadFilters: async (hostIdArg) => {
    const hostId = hostIdArg ?? useWorkspaceStore.getState().activeHostId;
    if (!hostId || !get().isRepo) return;
    try {
      const q = new URLSearchParams({ host: hostId });
      if (get().activeRepo) q.set("repo", get().activeRepo);
      const data = await api<{ authors: string[]; paths: string[] }>(`/api/git/filters?${q.toString()}`);
      set({ authors: data.authors, paths: data.paths });
    } catch {
      // ignore
    }
  },
  loadLog: async (resetList, overrideQuery) => {
    const hostId = useWorkspaceStore.getState().activeHostId;
    if (!hostId || !get().isRepo) return;
    const seq = ++logSeq;
    const nextQuery = overrideQuery ? { ...get().query, ...overrideQuery } : get().query;
    const skip = resetList ? 0 : get().commits.length;
    set({ loadingLog: true, query: nextQuery });
    try {
      const resp = await api<GitLogResponse>("/api/git/log", {
        method: "POST",
        body: JSON.stringify({
          host: hostId,
          repo: get().activeRepo || undefined,
          text: nextQuery.text || undefined,
          branches: nextQuery.branches ?? [],
          branchScope: nextQuery.branchScope ?? "all",
          authors: nextQuery.authors ?? [],
          sinceDays: nextQuery.sinceDays,
          paths: nextQuery.paths ?? [],
          filePath: get().fileHistoryPath ?? nextQuery.filePath ?? undefined,
          firstParent: nextQuery.firstParent ?? false,
          pinTrunk: nextQuery.pinTrunk ?? true,
          skip,
          limit: 500,
        }),
      });
      if (seq !== logSeq) return;
      const merged = resetList ? resp.commits : [...get().commits, ...resp.commits];
      const nextSelected =
        resetList
          ? get().selectedOid && merged.some((c) => c.oid === get().selectedOid)
            ? get().selectedOid
            : merged[0]?.oid ?? null
          : get().selectedOid;
      set({
        commits: merged,
        complete: resp.complete,
        hasMore: resp.hasMore,
        graphless: resp.graphless,
        repoName: resp.repoName || get().repoName,
        loadingLog: false,
        selectedOid: nextSelected,
      });
      if (resetList && nextSelected) {
        void get().selectCommit(nextSelected);
      }
    } catch (e) {
      if (seq !== logSeq) return;
      set({ loadingLog: false });
      useWorkspaceStore.getState().toast(`加载 Git 日志失败：${apiMessage(e)}`, "error");
    }
  },
  selectCommit: async (oid) => {
    set({ selectedOid: oid });
    const hostId = useWorkspaceStore.getState().activeHostId;
    if (!hostId || !oid) {
      set({ details: null });
      return;
    }
    set({ loadingDetails: true });
    try {
      const q = new URLSearchParams({ host: hostId, oid });
      if (get().activeRepo) q.set("repo", get().activeRepo);
      const details = await api<GitCommitDetailsResponse>(`/api/git/commit?${q.toString()}`);
      if (get().selectedOid === oid) {
        set({ details, loadingDetails: false });
      }
    } catch {
      if (get().selectedOid === oid) {
        set({ loadingDetails: false });
      }
    }
  },
  setQuery: async (patch) => {
    await get().loadLog(true, patch);
  },
  clearFilters: async () => {
    set({ fileHistoryPath: null });
    await get().loadLog(true, { ...DEFAULT_QUERY });
  },
  openFileHistory: async (relPath) => {
    if (!relPath) {
      set({ fileHistoryPath: null });
      await get().loadLog(true);
      return;
    }
    set((s) => ({
      fileHistoryPath: relPath,
      fileHistoryTabs: s.fileHistoryTabs.includes(relPath)
        ? s.fileHistoryTabs
        : [...s.fileHistoryTabs, relPath],
    }));
    await get().loadLog(true);
  },
  closeFileHistoryTab: async (relPath) => {
    const s = get();
    const nextTabs = s.fileHistoryTabs.filter((p) => p !== relPath);
    const nextActive = s.fileHistoryPath === relPath ? null : s.fileHistoryPath;
    set({ fileHistoryTabs: nextTabs, fileHistoryPath: nextActive });
    if (s.fileHistoryPath === relPath) {
      await get().loadLog(true);
    }
  },
  setMaximized: (maximized) => set({ maximized }),
  runAction: async (path, body, method = "POST") => {
    const hostId = useWorkspaceStore.getState().activeHostId;
    if (!hostId) return false;
    try {
      const res = await api<{ ok: boolean; message: string }>(path, {
        method,
        body: JSON.stringify({ host: hostId, repo: get().activeRepo || undefined, ...body }),
      });
      if (res.message) useWorkspaceStore.getState().toast(res.message, "ok");
      await get().refreshAll(hostId);
      return true;
    } catch (e) {
      useWorkspaceStore.getState().toast(apiMessage(e), "error");
      return false;
    }
  },
}));
