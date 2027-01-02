import { create } from "zustand";

export interface TerminalTabItem {
  id: string;
  title: string;
  shell?: string;
  splitPartnerId?: string;
}

interface TerminalStore {
  open: boolean;
  maximized: boolean;
  activeMode: "terminal" | "problems";
  tabs: TerminalTabItem[];
  activeTabId: string | null;
  splitIds: string[];
  pendingCommand: { id: string; command: string } | null;
  setOpen: (open: boolean) => void;
  setMaximized: (max: boolean) => void;
  setActiveMode: (mode: "terminal" | "problems") => void;
  addTerminal: (title?: string, split?: boolean, shell?: string) => string;
  closeTerminal: (id: string) => void;
  setActiveTab: (id: string) => void;
  updateTitle: (id: string, title: string) => void;
  queueCommand: (command: string) => void;
  consumePendingCommand: (targetId: string) => string | null;
  reset: () => void;
}

let termSeq = 0;

export const useTerminalStore = create<TerminalStore>((set, get) => ({
  open: true,
  maximized: false,
  activeMode: "terminal",
  tabs: [],
  activeTabId: null,
  splitIds: [],
  pendingCommand: null,
  setOpen: (open) => {
    set({ open });
    if (open && get().tabs.length === 0) {
      get().addTerminal();
    }
  },
  setMaximized: (maximized) => set({ maximized }),
  setActiveMode: (activeMode) => set({ activeMode, open: true }),
  addTerminal: (title, split = false, shell) => {
    const id = `term-${++termSeq}`;
    const label = title ?? (shell ? `${shell}` : `终端 ${termSeq}`);
    set((s) => {
      if (split && s.activeTabId) {
        return {
          open: true,
          activeMode: "terminal",
          tabs: [...s.tabs, { id, title: label, shell }],
          splitIds: [...new Set([...s.splitIds, s.activeTabId, id])],
          activeTabId: id,
        };
      }
      return {
        open: true,
        activeMode: "terminal",
        tabs: [...s.tabs, { id, title: label, shell }],
        activeTabId: id,
        splitIds: [],
      };
    });
    return id;
  },
  closeTerminal: (id) => {
    const { tabs, activeTabId, splitIds } = get();
    const next = tabs.filter((t) => t.id !== id);
    const nextSplit = splitIds.filter((s) => s !== id);
    const nextActive =
      activeTabId === id ? next[next.length - 1]?.id ?? null : activeTabId;
    set({
      tabs: next,
      activeTabId: nextActive,
      splitIds: nextSplit.length >= 2 ? nextSplit : [],
      open: next.length > 0 ? get().open : false,
    });
  },
  setActiveTab: (activeTabId) => set((s) => ({ activeTabId, activeMode: "terminal", splitIds: s.splitIds.includes(activeTabId) ? s.splitIds : [] })),
  updateTitle: (id, title) =>
    set((s) => ({
      tabs: s.tabs.map((t) => (t.id === id ? { ...t, title } : t)),
    })),
  queueCommand: (command) => {
    const st = get();
    let targetId = st.activeTabId;
    if (!targetId) {
      targetId = st.addTerminal();
    } else if (!st.open || st.activeMode !== "terminal") {
      set({ open: true, activeMode: "terminal" });
    }
    set({ pendingCommand: { id: targetId, command } });
  },
  consumePendingCommand: (targetId) => {
    const pending = get().pendingCommand;
    if (!pending || pending.id !== targetId) return null;
    set({ pendingCommand: null });
    return pending.command;
  },
  reset: () => set({ tabs: [], activeTabId: null, splitIds: [], maximized: false, pendingCommand: null }),
}));
