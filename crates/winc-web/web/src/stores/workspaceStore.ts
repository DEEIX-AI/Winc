import { create } from "zustand";
import { api, apiMessage, encodeUrlPath, withBase } from "../api/client";
import type { HostInfo, ListEntry, ListResponse, OpenResponse, SidebarView } from "../types";
import { usePrefsStore } from "./prefsStore";

export interface ToastItem {
  id: number;
  text: string;
  kind: "info" | "ok" | "error";
}

export interface SearchRequest {
  text: string;
  caseSensitive?: boolean;
  wholeWord?: boolean;
  regex?: boolean;
  nonce: number;
}

interface WorkspaceStore {
  authChecked: boolean;
  loggedIn: boolean;
  authMode: "none" | "password";
  gatewayVersion: string;
  hosts: HostInfo[];
  activeHostId: string | null;
  activeView: SidebarView;
  expandedDirs: Set<string>;
  dirCache: Record<string, ListEntry[]>;
  selectedTreePath: string | null;
  selectedTreeKind: string | null;
  treeFilterOpen: boolean;
  treeFilter: string;
  notice: string;
  toasts: ToastItem[];
  searchRequest: SearchRequest | null;
  setAuth: (loggedIn: boolean, mode: "none" | "password", version?: string) => void;
  setHosts: (hosts: HostInfo[]) => void;
  refreshHosts: () => Promise<HostInfo[]>;
  openHostPath: (path: string, hostId?: string, updateUrl?: boolean) => Promise<OpenResponse | null>;
  connectHost: (hostId: string) => Promise<void>;
  setActiveView: (view: SidebarView) => void;
  loadDir: (relPath: string, force?: boolean) => Promise<ListEntry[]>;
  refreshTree: () => Promise<void>;
  toggleDir: (relPath: string) => Promise<void>;
  collapseAllDirs: () => void;
  expandAllDirs: () => Promise<void>;
  setSelectedTree: (path: string | null, kind: string | null) => void;
  setTreeFilterOpen: (open: boolean) => void;
  setTreeFilter: (text: string) => void;
  setNotice: (text: string) => void;
  toast: (text: string, kind?: "info" | "ok" | "error") => void;
  dismissToast: (id: number) => void;
  requestSearch: (text: string, opts?: { caseSensitive?: boolean; wholeWord?: boolean; regex?: boolean }) => void;
  activeHost: () => HostInfo | undefined;
}

let toastSeq = 0;
let searchReqSeq = 0;

function baseFolderName(path: string): string {
  const clean = path.replace(/\/+$/, "");
  const idx = clean.lastIndexOf("/");
  return idx >= 0 ? clean.slice(idx + 1) || "/" : clean;
}

export const useWorkspaceStore = create<WorkspaceStore>((set, get) => ({
  authChecked: false,
  loggedIn: false,
  authMode: "none",
  gatewayVersion: "",
  hosts: [],
  activeHostId: null,
  activeView: "files",
  expandedDirs: new Set<string>(),
  dirCache: {},
  selectedTreePath: null,
  selectedTreeKind: null,
  treeFilterOpen: false,
  treeFilter: "",
  notice: "",
  toasts: [],
  searchRequest: null,
  requestSearch: (text, opts) => {
    usePrefsStore.getState().update({ sidebarOpen: true });
    set({
      activeView: "search",
      searchRequest: {
        text,
        caseSensitive: opts?.caseSensitive,
        wholeWord: opts?.wholeWord,
        regex: opts?.regex,
        nonce: ++searchReqSeq,
      },
    });
  },
  setAuth: (loggedIn, authMode, version) =>
    set((s) => ({
      authChecked: true,
      loggedIn,
      authMode,
      gatewayVersion: version ?? s.gatewayVersion,
    })),
  setHosts: (hosts) => set({ hosts }),
  refreshHosts: async () => {
    const hosts = await api<HostInfo[]>("/api/hosts");
    set({ hosts });
    return hosts;
  },
  activeHost: () => {
    const { hosts, activeHostId } = get();
    return hosts.find((h) => h.id === activeHostId);
  },
  connectHost: async (hostId) => {
    try {
      await api(`/api/hosts/${encodeURIComponent(hostId)}/connect`, { method: "POST" });
      for (let i = 0; i < 90; i++) {
        await new Promise((r) => setTimeout(r, 500));
        const list = await get().refreshHosts();
        const h = list.find((item) => item.id === hostId);
        if (h?.state === "connected") {
          set({ activeHostId: hostId, expandedDirs: new Set(), dirCache: {} });
          void get().loadDir("", true);
          return;
        }
        if (h?.state === "error") {
          get().toast(`连接失败：${h.error ?? "未知错误"}`, "error");
          return;
        }
      }
    } catch (e) {
      get().toast(`连接失败：${apiMessage(e)}`, "error");
    }
  },
  openHostPath: async (path, hostId, updateUrl = true) => {
    const targetId = hostId ?? get().activeHostId ?? get().hosts[0]?.id;
    if (!targetId) return null;
    const host = get().hosts.find((h) => h.id === targetId);
    if (!host) return null;
    if (host.state !== "connected") {
      await get().connectHost(targetId);
    }
    try {
      const resp = await api<OpenResponse>(`/api/hosts/${encodeURIComponent(targetId)}/open`, {
        method: "POST",
        body: JSON.stringify({ path }),
      });
      set((s) => {
        const exists = s.hosts.some((h) => h.id === resp.host.id);
        const hosts = exists
          ? s.hosts.map((h) => (h.id === resp.host.id ? resp.host : h))
          : [...s.hosts, resp.host];
        return {
          hosts,
          activeHostId: resp.host.id,
          expandedDirs: new Set<string>(),
          dirCache: {},
          selectedTreePath: null,
          selectedTreeKind: null,
        };
      });
      if (resp.host.rootReal) {
        usePrefsStore.getState().recordRecent({
          hostId: resp.host.id,
          path: resp.host.rootReal,
          name: baseFolderName(resp.host.rootReal),
        });
        if (updateUrl) {
          try {
            if (resp.host.id === "local" && resp.host.rootReal.startsWith("/")) {
              history.replaceState(null, "", withBase(encodeUrlPath(resp.host.rootReal)));
            } else {
              const p = new URLSearchParams({ folder: resp.host.rootReal, host: resp.host.id });
              history.replaceState(null, "", withBase(`/?${p.toString()}`));
            }
          } catch {
            // ignore
          }
        }
      }
      await get().loadDir("", true);
      return resp;
    } catch (e) {
      get().toast(`打开 ${path} 失败：${apiMessage(e)}`, "error");
      return null;
    }
  },
  setActiveView: (activeView) => set({ activeView }),
  loadDir: async (relPath, force = false) => {
    const { activeHostId, dirCache } = get();
    if (!activeHostId) return [];
    if (!force && dirCache[relPath]) return dirCache[relPath];
    const resp = await api<ListResponse>(
      `/api/fs/list?host=${encodeURIComponent(activeHostId)}&path=${encodeURIComponent(relPath)}`,
    );
    const sorted = [...resp.entries].sort((a, b) => {
      const ad = a.kind === "dir" ? 0 : 1;
      const bd = b.kind === "dir" ? 0 : 1;
      if (ad !== bd) return ad - bd;
      return a.name.localeCompare(b.name);
    });
    set((s) => ({ dirCache: { ...s.dirCache, [relPath]: sorted } }));
    return sorted;
  },
  refreshTree: async () => {
    const { expandedDirs, loadDir } = get();
    const dirs = ["", ...expandedDirs];
    await Promise.all(dirs.map((d) => loadDir(d, true).catch(() => [])));
  },
  toggleDir: async (relPath) => {
    const next = new Set(get().expandedDirs);
    if (next.has(relPath)) {
      next.delete(relPath);
      set({ expandedDirs: next });
    } else {
      next.add(relPath);
      set({ expandedDirs: next });
      await get().loadDir(relPath, false);
    }
  },
  collapseAllDirs: () => set({ expandedDirs: new Set() }),
  expandAllDirs: async () => {
    const root = await get().loadDir("", true);
    const next = new Set(get().expandedDirs);
    for (const entry of root) {
      if (entry.kind === "dir" && !entry.name.startsWith(".") && entry.name !== "node_modules" && entry.name !== "target") {
        next.add(entry.name);
      }
    }
    set({ expandedDirs: next });
    await Promise.all([...next].map((d) => get().loadDir(d, false).catch(() => [])));
  },
  setSelectedTree: (selectedTreePath, selectedTreeKind) =>
    set({ selectedTreePath, selectedTreeKind }),
  setTreeFilterOpen: (treeFilterOpen) =>
    set((s) => ({ treeFilterOpen, treeFilter: treeFilterOpen ? s.treeFilter : "" })),
  setTreeFilter: (treeFilter) => set({ treeFilter }),
  setNotice: (notice) => set({ notice }),
  toast: (text, kind = "info") => {
    const id = ++toastSeq;
    set((s) => ({ toasts: [...s.toasts, { id, text, kind }] }));
    setTimeout(() => get().dismissToast(id), kind === "error" ? 5000 : 3000);
  },
  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));
