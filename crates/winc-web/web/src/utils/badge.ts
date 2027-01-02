import type { Palette } from "../types";

/** Exact port of `Palette::project_badge` from crates/winc-theme/src/lib.rs */
export function projectBadge(
  name: string,
  colorIndex: number,
  palette: Palette | null,
): { initials: string; bg: string; fg: string } {
  const chars = [...name].filter((c) => /[\p{L}\p{N}]/u.test(c));
  let cells = 0;
  let initials = "";
  for (const ch of chars) {
    const isWide = ch.charCodeAt(0) > 0x7f && /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe10-\ufe19\ufe30-\ufe6f\uff00-\uff60\uffe0-\uffe6]/.test(ch);
    const w = isWide ? 2 : 1;
    if (cells + w > 2) break;
    initials += ch.toUpperCase();
    cells += w;
  }
  if (!initials) initials = "W";
  const badges = palette?.badges ?? [
    ["#d9475d", "#ffffff"],
    ["#de7333", "#ffffff"],
    ["#b98618", "#ffffff"],
    ["#3e9c58", "#ffffff"],
    ["#1f948c", "#ffffff"],
    ["#2e86c7", "#ffffff"],
    ["#4767db", "#ffffff"],
    ["#8454d4", "#ffffff"],
    ["#c14596", "#ffffff"],
    ["#637189", "#ffffff"],
  ];
  const idx = ((colorIndex % badges.length) + badges.length) % badges.length;
  return { initials, bg: badges[idx][0], fg: badges[idx][1] };
}

export function hashColorIndex(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0) % 10;
}

export function authorAvatar(
  author: string,
  email: string,
  palette: Palette | null,
): { letter: string; bg: string; fg: string } {
  const key = (email || author || "?").trim().toLowerCase();
  const letter = ([...(author.trim() || "?")][0] ?? "?").toUpperCase();
  const badges = palette?.badges ?? [["#2e86c7", "#ffffff"]];
  const idx = hashColorIndex(key) % badges.length;
  return { letter, bg: badges[idx][0], fg: badges[idx][1] };
}

export function formatGitListTime(unixSeconds: number, local: string): string {
  const now = new Date();
  const dt = new Date(unixSeconds * 1000);
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfYesterday = startOfToday - 86_400_000;
  const hhmm = local.length >= 16 ? local.slice(11, 16) : `${String(dt.getHours()).padStart(2, "0")}:${String(dt.getMinutes()).padStart(2, "0")}`;
  if (dt.getTime() >= startOfToday) return `今天 ${hhmm}`;
  if (dt.getTime() >= startOfYesterday) return `昨天 ${hhmm}`;
  return local.length >= 10 ? local.slice(0, 10) : `${dt.getFullYear()}-${String(dt.getMonth() + 1).padStart(2, "0")}-${String(dt.getDate()).padStart(2, "0")}`;
}
