import { create } from "zustand";
import { api } from "../api/client";
import type { ColorMode, Palette, ThemeEntry, ThemesResponse } from "../types";

interface ThemeStore {
  loaded: boolean;
  themes: ThemeEntry[];
  defaultLight: string;
  defaultDark: string;
  activeTheme: ThemeEntry | null;
  systemDark: boolean;
  loadThemes: () => Promise<void>;
  applyTheme: (mode: ColorMode, lightId: string, darkId: string) => void;
  importCustomTheme: (entry: ThemeEntry) => void;
  setSystemDark: (dark: boolean) => void;
}

const CUSTOM_THEMES_KEY = "winc-web.customThemes";

function readCustomThemes(): ThemeEntry[] {
  try {
    const raw = localStorage.getItem(CUSTOM_THEMES_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as unknown;
    return Array.isArray(parsed) ? (parsed as ThemeEntry[]).filter((t) => t && t.id && t.palette) : [];
  } catch {
    return [];
  }
}

function hexMix(bg: string, tint: string, t: number): string {
  const parse = (h: string) => {
    const clean = h.replace("#", "");
    return [
      parseInt(clean.slice(0, 2), 16),
      parseInt(clean.slice(2, 4), 16),
      parseInt(clean.slice(4, 6), 16),
    ];
  };
  if (!bg.startsWith("#") || !tint.startsWith("#")) return bg;
  const [br, bg_, bb] = parse(bg);
  const [tr, tg, tb] = parse(tint);
  const mix = (a: number, b: number) => Math.round(a + (b - a) * t);
  return `rgb(${mix(br, tr)}, ${mix(bg_, tg)}, ${mix(bb, tb)})`;
}

export function applyPaletteToRoot(palette: Palette): void {
  const root = document.documentElement;
  root.removeAttribute("data-theme-pending");
  root.style.colorScheme = palette.dark ? "dark" : "light";
  root.dataset.dark = palette.dark ? "true" : "false";

  const set = (k: string, v: string) => root.style.setProperty(k, v);
  set("--frame-bg", palette.frameBg);
  set("--sidebar-bg", palette.sidebarBg);
  set("--editor-bg", palette.editorBg);
  set("--popup-bg", palette.popupBg);
  set("--tab-fill", palette.tabFill);
  set("--tab-edge", palette.tabEdge);
  set("--group-bg", palette.groupBg);
  set("--border", palette.border);
  set("--popup-border", palette.popupBorder);
  set("--shadow", palette.shadow);
  set("--tab-divider", palette.tabDivider);
  set("--scrim", palette.scrim);
  set("--scrim-strong", palette.scrimStrong);
  set("--text", palette.text);
  set("--text-muted", palette.textMuted);
  set("--text-dim", palette.textDim);
  set("--text-on-accent", palette.textOnAccent);
  set("--accent", palette.accent);
  set("--accent-fill", palette.accentFill);
  set("--error", palette.error);
  set("--warning", palette.warning);
  set("--hover", palette.hover);
  set("--selected", palette.selected);
  set("--selected-inactive", palette.selectedInactive);
  set("--selected-unfocused", palette.selectedUnfocused);
  set("--current-file", palette.currentFile);
  set("--switch-off", palette.switchOff);
  set("--switch-knob", palette.switchKnob);
  set("--separator", palette.separator);
  set("--folder", palette.folder);
  set("--gutter-text", palette.gutterText);
  set("--gutter-text-current", palette.gutterTextCurrent);
  set("--current-line", palette.currentLine);
  set("--selection", palette.selection);
  set("--selection-inactive", palette.selectionInactive);
  set("--caret", palette.caret);
  set("--indent-guide", palette.indentGuide);
  set("--indent-guide-active", palette.indentGuideActive);
  set("--search-match", palette.searchMatch);
  set("--search-current", palette.searchCurrent);
  set("--search-ruler", palette.searchRuler);
  set("--match-brace", palette.matchBrace);
  set("--occurrence", palette.occurrence);
  set("--occurrence-write", palette.occurrenceWrite);
  set("--scrollbar", palette.scrollbar);
  set("--scrollbar-active", palette.scrollbarActive);
  set("--drop-target", palette.dropTarget);
  set("--modified-dot", palette.modifiedDot);
  set("--git-modified", palette.gitModified);
  set("--git-added", palette.gitAdded);
  set("--git-deleted", palette.gitDeleted);
  set("--git-conflict", palette.gitConflict);
  set("--git-untracked", palette.gitUntracked);
  set("--diff-modified-line", palette.diffModified.line);
  set("--diff-modified-word", palette.diffModified.word);
  set("--diff-modified-head", palette.diffModified.head);
  set("--diff-modified-edge", palette.diffModified.edge);
  set("--diff-modified-mark", palette.diffModified.mark);
  set("--diff-added-line", palette.diffAdded.line);
  set("--diff-added-word", palette.diffAdded.word);
  set("--diff-added-head", palette.diffAdded.head);
  set("--diff-added-edge", palette.diffAdded.edge);
  set("--diff-added-mark", palette.diffAdded.mark);
  set("--diff-deleted-line", palette.diffDeleted.line);
  set("--diff-deleted-word", palette.diffDeleted.word);
  set("--diff-deleted-head", palette.diffDeleted.head);
  set("--diff-deleted-edge", palette.diffDeleted.edge);
  set("--diff-deleted-mark", palette.diffDeleted.mark);
  set("--terminal-fg", palette.terminalFg);
  set("--terminal-bg", palette.terminalBg);
  set("--terminal-cursor", palette.terminalCursor);
  set("--terminal-selection", palette.terminalSelection);

  // Segmented control raised pill (matches view/workspace/panel.rs segment_colors)
  if (palette.dark) {
    set("--segment-raised", hexMix(palette.sidebarBg, "#ffffff", 0.11));
    set("--segment-edge", "rgba(255, 255, 255, 0.10)");
  } else {
    set("--segment-raised", hexMix(palette.sidebarBg, "#ffffff", 0.85));
    set("--segment-edge", "rgba(0, 0, 0, 0.10)");
  }

  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute("content", palette.frameBg);
}

const initialDark =
  typeof window !== "undefined" &&
  window.matchMedia?.("(prefers-color-scheme: dark)").matches;

export const useThemeStore = create<ThemeStore>((set, get) => ({
  loaded: false,
  themes: [],
  defaultLight: "winc-day",
  defaultDark: "winc-night",
  activeTheme: null,
  systemDark: initialDark,
  loadThemes: async () => {
    try {
      const resp = await api<ThemesResponse>("/api/themes");
      const custom = readCustomThemes();
      const merged = [
        ...resp.themes.filter((t) => !custom.some((c) => c.id === t.id)),
        ...custom,
      ];
      set({
        loaded: true,
        themes: merged,
        defaultLight: resp.defaultLight,
        defaultDark: resp.defaultDark,
      });
    } catch {
      set({ loaded: true, themes: readCustomThemes() });
    }
  },
  applyTheme: (mode, lightId, darkId) => {
    const { themes, defaultLight, defaultDark, systemDark } = get();
    const wantDark = mode === "dark" ? true : mode === "light" ? false : systemDark;
    const targetId = wantDark ? darkId || defaultDark : lightId || defaultLight;
    const fallback = themes.find((t) => t.dark === wantDark) ?? themes[0];
    const found = themes.find((t) => t.id === targetId) ?? fallback;
    if (found) {
      applyPaletteToRoot(found.palette);
      set({ activeTheme: found });
    }
  },
  importCustomTheme: (entry) => {
    const custom = [...readCustomThemes().filter((t) => t.id !== entry.id), entry];
    try {
      localStorage.setItem(CUSTOM_THEMES_KEY, JSON.stringify(custom));
    } catch {
      // ignore quota error
    }
    set((s) => ({
      themes: [...s.themes.filter((t) => t.id !== entry.id), entry],
    }));
    applyPaletteToRoot(entry.palette);
    set({ activeTheme: entry });
  },
  setSystemDark: (dark) => set({ systemDark: dark }),
}));
