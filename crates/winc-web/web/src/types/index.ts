export interface DiffShade {
  line: string;
  word: string;
  head: string;
  edge: string;
  mark: string;
}

export interface Palette {
  dark: boolean;
  frameBg: string;
  sidebarBg: string;
  editorBg: string;
  popupBg: string;
  tabFill: string;
  tabEdge: string;
  groupBg: string;
  border: string;
  popupBorder: string;
  shadow: string;
  tabDivider: string;
  scrim: string;
  scrimStrong: string;
  text: string;
  textMuted: string;
  textDim: string;
  textOnAccent: string;
  accent: string;
  accentFill: string;
  error: string;
  warning: string;
  hover: string;
  selected: string;
  selectedInactive: string;
  selectedUnfocused: string;
  currentFile: string;
  switchOff: string;
  switchKnob: string;
  separator: string;
  folder: string;
  gutterText: string;
  gutterTextCurrent: string;
  currentLine: string;
  selection: string;
  selectionInactive: string;
  caret: string;
  indentGuide: string;
  indentGuideActive: string;
  searchMatch: string;
  searchCurrent: string;
  searchRuler: string;
  matchBrace: string;
  occurrence: string;
  occurrenceWrite: string;
  scrollbar: string;
  scrollbarActive: string;
  rulerOccurrence: string;
  rulerOccurrenceWrite: string;
  rulerCaret: string;
  dropTarget: string;
  modifiedDot: string;
  gitModified: string;
  gitAdded: string;
  gitDeleted: string;
  gitConflict: string;
  gitUntracked: string;
  diffModified: DiffShade;
  diffAdded: DiffShade;
  diffDeleted: DiffShade;
  badges: [string, string][];
  gitLanes: string[];
  syntaxText: string;
  syntaxKeyword: string;
  syntaxType: string;
  syntaxString: string;
  syntaxNumber: string;
  syntaxComment: string;
  syntaxFunction: string;
  syntaxDecorator: string;
  syntaxProperty: string;
  syntaxInterpolation: string;
  syntaxVariable: string;
  syntaxParameter: string;
  syntaxConstant: string;
  syntaxNamespace: string;
  syntaxBuiltin: string;
  syntaxOperator: string;
  syntaxTag: string;
  syntaxAttribute: string;
  syntaxEscape: string;
  syntaxMacro: string;
  syntaxVariant: string;
  terminalFg: string;
  terminalBg: string;
  terminalCursor: string;
  terminalCursorText: string;
  terminalSelection: string;
  terminalSelectionInactive: string;
  ansi: string[];
  tintedTab: boolean;
  tintedRows: boolean;
}

export interface ThemeEntry {
  id: string;
  dark: boolean;
  names: Record<string, string>;
  palette: Palette;
}

export interface ThemesResponse {
  defaultLight: string;
  defaultDark: string;
  themes: ThemeEntry[];
}

export interface MeResponse {
  user: string;
  version: string;
  csrfToken: string;
  auth: "none" | "password";
}

export interface ForwardInfo {
  host: string;
  port: number;
  local: number;
}

export interface HostInfo {
  id: string;
  label: string;
  root: string;
  state: "disconnected" | "connecting" | "connected" | "error";
  stalled: boolean;
  error?: string;
  rootReal?: string;
  lsp?: string[];
  forwards?: ForwardInfo[];
}

export interface ListEntry {
  name: string;
  kind: "file" | "dir" | "symlink" | "other";
  unrepresentable?: boolean;
}

export interface ListResponse {
  path: string;
  entries: ListEntry[];
  truncated: boolean;
}

export type ReadResponse =
  | {
      kind: "text";
      content: string;
      version: string;
      eol: "lf" | "crlf" | "mixed";
      bom: boolean;
      size: number;
    }
  | { kind: "binary"; size: number }
  | { kind: "tooLarge"; size: number };

export interface WriteResponse {
  version: string;
}

export interface FilesResponse {
  files: string[];
  truncated: boolean;
}

export interface OpenResponse {
  host: HostInfo;
  file?: string;
}

export interface TerminalCreateResponse {
  id: string;
  expires: number;
}

export interface SearchMatch {
  line: number;
  cols: [number, number];
  preview: string;
  highlight: [number, number];
}

export interface SearchFileResult {
  file: string;
  matches: SearchMatch[];
  lossy: boolean;
}

export type SidebarView = "files" | "search" | "commit";
export type TerminalDock = "bottom" | "right";
export type ColorMode = "system" | "light" | "dark";
export type Locale = "zh-CN" | "en-US";
export type KeymapPreset = "winc" | "vscode" | "idea";

export interface RecentProject {
  hostId: string;
  path: string;
  name: string;
  badgeColor: number;
  openedAt: number;
}

export interface Prefs {
  colorMode: ColorMode;
  lightTheme: string;
  darkTheme: string;
  terminalFollowTheme: boolean;
  terminalDark: boolean;
  locale: Locale;
  uiFontSize: number;
  codeFontSize: number;
  codeLineHeight: number;
  codeFontFamily: string;
  terminalFontSize: number;
  terminalLineHeight: number;
  tabWidth: number;
  wordWrap: boolean;
  showLineNumbers: boolean;
  showMinimap: boolean;
  stickyScroll: boolean;
  renderWhitespace: boolean;
  vimMode: boolean;
  fullTabNames: boolean;
  compactFolders: boolean;
  showIndentGuides: boolean;
  autoSave: boolean;
  formatOnSave: boolean;
  commitMode: "staged" | "checked";
  gitLogPinTrunk: boolean;
  gitLogShowBranches: boolean;
  gitLogShowDetails: boolean;
  gitLogShowAvatar: boolean;
  gitLogShowDate: boolean;
  gitLogShowAuthor: boolean;
  gitLogFlatFiles: boolean;
  sidebarWidth: number;
  sidebarOpen: boolean;
  terminalHeight: number;
  terminalWidth: number;
  terminalDock: TerminalDock;
  gitPanelHeight: number;
  gitPanelOpen: boolean;
  gitLogBranchesWidth: number;
  gitLogDetailsWidth: number;
  gitLogInfoOpen: boolean;
  openEditorsOpen: boolean;
  outlineOpen: boolean;
  outlineHeight: number;
  keymapPreset: KeymapPreset;
  customShortcuts: Record<string, string>;
  recentProjects: RecentProject[];
  inlineBlame: boolean;
  showControlChars: boolean;
  showNewlineMarks: boolean;
  dragAndDropEditing: boolean;
  detectLanguageOnPaste: boolean;
  formatOnSaveFix: boolean;
  bookmarks: Record<string, number[]>;
  searchHistory: string[];
  commitTreeView: boolean;
  treeSortOrder: "name" | "type" | "foldersFirst";
  uiScale: number;
  backgroundImageUrl: string;
  backgroundOpacity: number;
  customFormatters: Record<string, string>;
}

export const DEFAULT_PREFS: Prefs = {
  colorMode: "system",
  lightTheme: "winc-day",
  darkTheme: "winc-night",
  terminalFollowTheme: true,
  terminalDark: false,
  locale: "zh-CN",
  uiFontSize: 13,
  codeFontSize: 13,
  codeLineHeight: 1.54,
  codeFontFamily: "",
  terminalFontSize: 13,
  terminalLineHeight: 1.54,
  tabWidth: 4,
  wordWrap: false,
  showLineNumbers: true,
  showMinimap: false,
  stickyScroll: true,
  renderWhitespace: false,
  vimMode: false,
  fullTabNames: false,
  compactFolders: false,
  showIndentGuides: true,
  autoSave: false,
  formatOnSave: false,
  commitMode: "staged",
  gitLogPinTrunk: true,
  gitLogShowBranches: true,
  gitLogShowDetails: true,
  gitLogShowAvatar: true,
  gitLogShowDate: true,
  gitLogShowAuthor: true,
  gitLogFlatFiles: true,
  sidebarWidth: 300,
  sidebarOpen: true,
  terminalHeight: 168,
  terminalWidth: 380,
  terminalDock: "bottom",
  gitPanelHeight: 330,
  gitPanelOpen: true,
  gitLogBranchesWidth: 215,
  gitLogDetailsWidth: 375,
  gitLogInfoOpen: true,
  openEditorsOpen: false,
  outlineOpen: false,
  outlineHeight: 200,
  keymapPreset: "winc",
  customShortcuts: {},
  recentProjects: [],
  inlineBlame: true,
  showControlChars: true,
  showNewlineMarks: false,
  dragAndDropEditing: true,
  detectLanguageOnPaste: true,
  formatOnSaveFix: false,
  bookmarks: {},
  searchHistory: [],
  commitTreeView: false,
  treeSortOrder: "foldersFirst",
  uiScale: 1,
  backgroundImageUrl: "",
  backgroundOpacity: 0.12,
  customFormatters: {},
};

// ---------- Git types ----------

export type GitChangeKind = "modified" | "added" | "deleted" | "renamed" | "untracked" | "conflicted";

export interface GitRepoInfo {
  root: string;
  name: string;
  rel: string;
  isCurrent: boolean;
  trusted: boolean;
  risks: string[];
  fingerprint?: string;
}

export interface GitStatusEntry {
  path: string;
  rel: string;
  from?: string;
  staged?: GitChangeKind;
  unstaged?: GitChangeKind;
  shown: GitChangeKind;
  letter: string;
  isDir: boolean;
  isSubmodule: boolean;
  added?: number;
  removed?: number;
}

export interface GitStatusResponse {
  repoRoot: string;
  headBranch?: string;
  headDetached?: string;
  headOid?: string;
  ahead: number;
  behind: number;
  userEmail: string;
  operation?: string;
  entries: GitStatusEntry[];
  decorations: Record<string, GitChangeKind>;
  ignored: string[];
  truncated: boolean;
  untrusted: boolean;
  risks: string[];
  fingerprint?: string;
  remotes: string[];
  lastCommit?: { oid: string; subject: string; local: string };
}

export interface GitBranch {
  name: string;
  fullRef: string;
  remote: boolean;
  current: boolean;
  upstream?: string;
  gone: boolean;
  oid: string;
  time: number;
  local: string;
  ahead: number;
  behind: number;
}

export interface GitWorktree {
  name: string;
  path: string;
  branch?: string;
  detached?: string;
  current: boolean;
  main: boolean;
  locked: boolean;
  prunable: boolean;
}

export interface GitBranchesResponse {
  branches: GitBranch[];
  tags: string[];
  remotes: string[];
  stashes: { name: string; oid: string; time: number; local: string; message: string }[];
  worktrees: GitWorktree[];
}

export interface GitRefBadge {
  kind: "head" | "detached" | "branch" | "remote" | "tag";
  name: string;
  mergedRemote?: string;
}

export interface GraphSegment {
  from: number;
  to: number;
  color: number;
  line: number;
  skips: boolean;
}

export interface GraphRowDto {
  lane: number;
  color: number;
  line: number;
  up: GraphSegment[];
  down: GraphSegment[];
  width: number;
}

export interface GitCommitDto {
  oid: string;
  shortOid: string;
  parents: string[];
  author: string;
  email: string;
  time: number;
  local: string;
  committed: number;
  committedLocal?: string;
  refs: GitRefBadge[];
  subject: string;
  isHead: boolean;
  graph?: GraphRowDto;
}

export interface GitLogQuery {
  text?: string;
  branches?: string[];
  branchScope?: "all" | "local" | "remote";
  authors?: string[];
  sinceDays?: number;
  paths?: string[];
  filePath?: string;
  firstParent?: boolean;
  pinTrunk?: boolean;
  skip?: number;
  limit?: number;
}

export interface GitLogResponse {
  commits: GitCommitDto[];
  complete: boolean;
  totalLoaded: number;
  hasMore: boolean;
  graphless: boolean;
  trunkOid?: string;
  repoName: string;
}

export interface GitCommitFileDto {
  path: string;
  rel: string;
  from?: string;
  change: GitChangeKind;
  added?: number;
  removed?: number;
  binary: boolean;
}

export interface GitCommitDetailsResponse {
  oid: string;
  shortOid: string;
  parents: string[];
  author: string;
  email: string;
  local: string;
  message: string;
  repoName: string;
  files: GitCommitFileDto[];
  branches: string[];
  totalAdded: number;
  totalRemoved: number;
}

export interface DiffHunkDto {
  oldStart: number;
  oldEnd: number;
  newStart: number;
  newEnd: number;
  kind: "added" | "deleted" | "modified";
  oldInline: [number, number][];
  newInline: [number, number][];
}

export interface GitDiffResponse {
  leftTitle: string;
  rightTitle: string;
  leftContent: string;
  rightContent: string;
  leftBinary: boolean;
  rightBinary: boolean;
  hunks: DiffHunkDto[];
  added: number;
  removed: number;
  editableRight: boolean;
  path: string;
}

export interface OutlineSymbol {
  name: string;
  detail?: string;
  kind: "function" | "method" | "class" | "struct" | "interface" | "enum" | "variable" | "constant" | "heading" | "property" | "module";
  line: number;
  endLine: number;
  children: OutlineSymbol[];
}

export interface DiagnosticItem {
  file: string;
  line: number;
  col: number;
  severity: "error" | "warning" | "info" | "hint";
  message: string;
  source?: string;
}

export interface TablePreviewResponse {
  sheets: string[];
  activeSheet: number;
  headers: string[];
  rows: string[][];
  truncated: boolean;
  totalRows: number;
}
