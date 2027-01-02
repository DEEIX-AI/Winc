import { create } from "zustand";
import { api } from "../api/client";
import { DEFAULT_PREFS, type Prefs, type RecentProject } from "../types";

interface PrefsStore {
  prefs: Prefs;
  loaded: boolean;
  load: () => Promise<void>;
  update: (patch: Partial<Prefs>) => void;
  recordRecent: (project: Omit<RecentProject, "openedAt" | "badgeColor">) => void;
}

let saveTimer: number | undefined;
let pendingPatch: Record<string, unknown> = {};

function flushPatch(): void {
  const payload = { ...pendingPatch };
  pendingPatch = {};
  if (Object.keys(payload).length === 0) return;
  void api("/api/prefs", {
    method: "PUT",
    body: JSON.stringify(payload),
  }).catch(() => {
    // Non-fatal: keep local prefs applied
  });
}

function hashBadgeColor(str: string): number {
  let h = 2166136261;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0) % 10;
}

export function applyTypography(prefs: Prefs): void {
  const root = document.documentElement;
  root.style.setProperty("--ui-font-size", `${prefs.uiFontSize}px`);
  root.style.setProperty("--ui-font-small", `${Math.max(10, prefs.uiFontSize - 1)}px`);
  root.style.setProperty("--code-font-size", `${prefs.codeFontSize}px`);
  root.style.setProperty(
    "--code-line-height",
    `${Math.max(12, Math.round(prefs.codeFontSize * prefs.codeLineHeight))}px`,
  );
  root.style.setProperty("--terminal-font-size", `${prefs.terminalFontSize}px`);
  root.style.setProperty(
    "--terminal-line-height",
    `${Math.max(12, Math.round(prefs.terminalFontSize * prefs.terminalLineHeight))}px`,
  );
  if (prefs.codeFontFamily.trim()) {
    root.style.setProperty(
      "--font-mono",
      `${prefs.codeFontFamily.trim()}, ui-monospace, "JetBrains Mono", Menlo, Consolas, monospace`,
    );
  }
}

export const usePrefsStore = create<PrefsStore>((set, get) => ({
  prefs: { ...DEFAULT_PREFS },
  loaded: false,
  load: async () => {
    try {
      const server = await api<Partial<Prefs>>("/api/prefs");
      const merged = { ...DEFAULT_PREFS, ...server };
      applyTypography(merged);
      set({ prefs: merged, loaded: true });
    } catch {
      applyTypography(DEFAULT_PREFS);
      set({ loaded: true });
    }
  },
  update: (patch) => {
    const next = { ...get().prefs, ...patch };
    applyTypography(next);
    set({ prefs: next });
    Object.assign(pendingPatch, patch);
    if (saveTimer) window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(flushPatch, 250);
  },
  recordRecent: (project) => {
    const { prefs, update } = get();
    const existing = prefs.recentProjects.find(
      (r) => r.hostId === project.hostId && r.path === project.path,
    );
    const entry: RecentProject = {
      ...project,
      badgeColor: existing?.badgeColor ?? hashBadgeColor(project.path),
      openedAt: Date.now(),
    };
    const next = [
      entry,
      ...prefs.recentProjects.filter(
        (r) => !(r.hostId === project.hostId && r.path === project.path),
      ),
    ].slice(0, 12);
    update({ recentProjects: next });
  },
}));
