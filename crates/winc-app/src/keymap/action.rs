//! 命令：显示名、英文名、分组、所属模块、能否在差异和终端里执行，以及是否在命令面板中列出。

use winc_i18n::t;

use super::*;

mod english;
mod list;

pub use list::ACTIONS;

/// 可以用快捷键或命令面板执行的命令。
///
/// 变体按所属分组（[`Group`]）依次排列；各命令的显示名见 [`Action::title`] 和 [`Action::english`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    ShowCommands,
    QuickOpen,
    GoToSymbol,
    GoToLine,
    GoToDefinition,
    OpenLink,
    FindReferences,
    GoBack,
    GoForward,
    Settings,
    ExportSettings,
    ImportSettings,
    ReleaseNotes,
    RecentNotices,
    KeyboardShortcuts,
    RecordKeys,

    NewFile,
    NewWindow,
    /// 从磁盘重新加载：重新扫描打开的目录，按磁盘核对已打开的文档，重启中断的监视。
    ReloadFromDisk,
    OpenFile,
    OpenFolder,
    /// 把一个目录加为窗口的附加目录。
    AddFolder,
    /// 把窗口中的目录另存为项目文件。
    SaveProjectAs,
    /// 选择项目文件并打开。
    OpenProject,
    RemoteConnect,
    RemoteDisconnect,
    OpenRecent,
    /// 清空最近列表。
    ClearRecent,
    /// 列出本窗口在当前目录中最近打开过的文件。
    OpenRecentFile,
    Save,
    SaveAs,
    CloseTab,
    CloseOtherTabs,
    CloseAllTabs,
    ReopenClosed,
    NextTab,
    PreviousTab,
    FocusTab1,
    FocusTab2,
    FocusTab3,
    FocusTab4,
    FocusTab5,
    FocusTab6,
    FocusTab7,
    FocusTab8,
    FocusTab9,
    /// 按最近使用的顺序切换标签页（见 `App::switch_tab`）。
    SwitchTab,
    /// 按最近使用的顺序反向切换标签页。
    SwitchTabBack,
    SplitRight,
    SplitDown,
    MoveToSplitRight,
    MoveToSplitDown,
    /// 把当前标签（多选时为选中的各个）连同未保存的修改移到新窗口。
    MoveToNewWindow,
    Unsplit,
    NextPane,
    PreviousPane,
    /// 切换是否展开前台窗格（见 `App::toggle_expanded_pane`）。
    ToggleExpandedPane,
    CloseFolder,
    CloseWindow,
    CopyPath,
    CopyRelativePath,
    /// 复制当前文件（焦点在文件树、搜索结果时为选中的那一项）的文件名。
    CopyFileName,
    /// 将文件树中选中的文件或目录复制为提示词。
    CopyAsPrompt,
    CopyReference,
    CopyAbsoluteReference,
    RevealInFinder,
    CopyActivePath,
    CopyKeyPath,
    RevealActiveFile,
    RevealActiveInTree,
    OpenInTerminal,
    /// 退出后再次启动，恢复上次的目录、标签和未保存的内容。
    Restart,
    Quit,

    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    ToggleComment,
    /// Markdown 中切换粗体（`**`）。
    MarkdownBold,
    /// Markdown 中切换斜体（`*`）。
    MarkdownItalic,
    /// Markdown 中切换行内代码（`` ` ``）。
    MarkdownCode,
    /// Markdown 中切换删除线（`~~`）。
    MarkdownStrikethrough,
    /// Markdown 中切换高亮（`==`）。
    MarkdownHighlight,
    /// Markdown 中设为一级标题；已经是时改回正文。
    MarkdownHeading1,
    /// Markdown 中设为二级标题。
    MarkdownHeading2,
    /// Markdown 中设为三级标题。
    MarkdownHeading3,
    /// Markdown 中设为四级标题。
    MarkdownHeading4,
    /// Markdown 中设为五级标题。
    MarkdownHeading5,
    /// Markdown 中设为六级标题。
    MarkdownHeading6,
    /// Markdown 中标题改回正文。
    MarkdownParagraph,
    /// Markdown 中选中的各行加上或去掉一层引用。
    MarkdownQuote,
    /// Markdown 中选中的各行改为有序列表，或去掉列表记号。
    MarkdownOrderedList,
    /// Markdown 中选中的各行改为无序列表，或去掉列表记号。
    MarkdownBulletList,
    /// Markdown 中把选中的各行放进代码块，或插入一个空的代码块。
    MarkdownCodeBlock,
    /// Markdown 中把选中的各行放进公式块，或插入一个空的公式块。
    MarkdownMathBlock,
    /// Markdown 中插入两列的表格。
    MarkdownTable,
    /// Markdown 中把选中的文字做成链接；剪贴板里是网址时作为地址。
    MarkdownLink,
    /// Markdown 中插入图片；选中的文字作为替代文字。
    MarkdownImage,
    /// Markdown 中切换专注模式。
    MarkdownFocusMode,
    /// Markdown 中切换打字机模式。
    MarkdownTypewriterMode,
    /// Markdown 中粘贴为纯文本。
    MarkdownPastePlain,
    DeleteLine,
    DeleteAllLeft,
    /// 与方向键、`Home` `End`、`⌫` `⌦` 相同的命令：macOS 上两套方案按各自编辑器的默认键位绑定
    /// `⌃` 字母键（见 [`App::press_editor_key`](crate::app::App)）。
    CursorLeft,
    CursorRight,
    CursorUp,
    CursorDown,
    CursorHome,
    CursorEnd,
    /// 光标移到这一行的第 0 列、末尾：不按折行分段，也不停在首个非空白字符处。
    CursorLineStart,
    CursorLineEnd,
    DeleteLeft,
    DeleteRight,
    DeleteAllRight,
    /// 剪切光标到行尾的文字；光标在行尾时剪切换行符。
    CutToLineEnd,
    TransposeLetters,
    /// 在光标处换行，光标留在原处。
    InsertLineBreak,
    InsertLineBelow,
    InsertLineAbove,
    /// 把光标所在行滚到编辑区中间。
    ScrollToCenter,
    IndentLines,
    OutdentLines,
    MoveLinesUp,
    MoveLinesDown,
    CopyLinesUp,
    CopyLinesDown,
    JoinLines,
    ExpandSelection,
    ShrinkSelection,
    AddCursorAbove,
    AddCursorBelow,
    AddNextOccurrence,
    SkipToNextOccurrence,
    SelectAllOccurrences,
    RemoveSecondaryCursors,
    AddCursorsToLineEnds,
    CursorUndo,
    CursorRedo,
    ColumnSelectUp,
    ColumnSelectDown,
    ColumnSelectLeft,
    ColumnSelectRight,
    JumpToBracket,
    TransformToUppercase,
    TransformToLowercase,
    TransformToTitlecase,
    SortLinesAscending,
    SortLinesDescending,
    TrimTrailingWhitespace,
    /// 把 `\uXXXX` 转义换成字符，或把 ASCII 以外的字符写成转义；没有选区时转换整个文件。
    UnescapeUnicode,
    EscapeUnicode,
    /// 美化 JSON：转换选区；没有选区时转换整个文件（文件是一个 JSON 值时），
    /// 或光标所在行中包住光标的 JSON。
    PrettyPrintJson,
    /// 压缩 JSON，转换的范围同 [`Action::PrettyPrintJson`]。
    MinifyJson,
    IndentUsingSpaces,
    IndentUsingTabs,
    ConvertIndentationToSpaces,
    ConvertIndentationToTabs,
    DetectIndentation,
    ChangeEndOfLine,
    ChangeLanguageMode,
    Fold,
    Unfold,
    ToggleFold,
    FoldRecursively,
    UnfoldRecursively,
    FoldAll,
    UnfoldAll,
    FoldLevel1,
    FoldLevel2,
    FoldLevel3,
    FoldLevel4,
    FoldLevel5,
    FoldLevel6,
    FoldLevel7,
    ToggleBookmark,
    NextBookmark,
    PreviousBookmark,
    ListBookmarks,
    ClearBookmarks,
    Format,
    FormatSelection,
    Fix,
    /// 把当前文档（有选区时是选中部分）与剪贴板中的文字比较。
    CompareWithClipboard,
    /// 把当前文档与磁盘上已保存的版本比较。
    CompareWithSaved,

    Find,
    Replace,
    FindNext,
    FindPrevious,
    HighlightWord,
    ClearWordHighlights,
    ReplaceOne,
    ReplaceAll,
    SelectAllMatches,
    ToggleCase,
    ToggleWord,
    ToggleRegex,
    FilterLines,
    FindInFiles,
    OpenSearchDialog,
    ReplaceInFiles,
    ReplaceAllInFiles,
    NextResult,
    PreviousResult,

    RenameFile,
    DeleteFile,
    DeleteFilePermanently,
    OpenSelected,
    PreviewSelected,
    FindInFolder,

    ToggleSidebar,
    FocusSidebar,
    ShowFiles,
    ShowOutline,
    IncreaseFontSize,
    DecreaseFontSize,
    ResetFontSize,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    /// 进入或退出窗口全屏。
    ToggleFullScreen,
    /// 切换当前窗口是否置顶。
    ToggleAlwaysOnTop,
    ThemeAuto,
    ThemeLight,
    ThemeDark,
    ToggleStickyScroll,
    /// 开启或关闭 Vim 模式。
    ToggleVimMode,
    ToggleWordWrap,
    /// 显示或隐藏编辑区右侧的缩略图。
    ToggleMinimap,
    /// 显示或隐藏行号。
    ToggleLineNumbers,
    /// 显示或隐藏状态栏。
    ToggleStatusBar,
    /// 全部显示或不显示空白符。
    ToggleWhitespace,
    TogglePreview,
    ShowPreviewSource,
    ShowPreviewSplit,
    ShowPreviewOnly,
    /// 把当前标签设为只读或恢复为可以编辑。
    ToggleReadOnly,
    /// 把窗口里的全部标签设为只读或恢复。
    ToggleReadOnlyAll,
    /// 启动当前文档的语言服务器。
    LspStart,
    /// 停止当前文档的语言服务器。
    LspStop,
    /// 重启当前文档的语言服务器。
    LspRestart,
    /// 跳到当前文档的下一处诊断。
    LspNextProblem,
    /// 跳到当前文档的上一处诊断。
    LspPreviousProblem,
    /// 显示光标处的语言服务器说明。
    LspHover,
    /// 请求语言服务器补全。
    LspComplete,
    /// 显示光标处的代码操作。
    LspCodeActions,
    /// 重命名光标处的符号。
    LspRename,
    NextDifference,
    PreviousDifference,
    /// 两个文件的比较中：把光标处的一段改动复制到左侧的文件。
    DiffCopyToLeft,
    /// 两个文件的比较中：把光标处的一段改动复制到右侧的文件。
    DiffCopyToRight,
    /// 差异里的下一个文件。
    NextDiffFile,
    /// 差异里的上一个文件。
    PreviousDiffFile,
    /// 切换差异的单栏显示和并排显示。
    ToggleDiffLayout,
    GitShowChanges,
    /// 打开「未提交的更改」标签：所有未提交的更改按文件依次排在一个标签里。
    GitShowAllChanges,
    /// 点击提交视图中的文件时是否在「未提交的更改」标签中查看（`git.combinedDiff`）。
    GitToggleCombinedDiff,
    /// 更改列表：显示选中文件的差异，焦点移到差异上。
    ChangesShowDiff,
    /// 更改列表：在编辑区打开选中的文件。
    ChangesOpenSource,
    /// 更改列表：回滚选中的文件（先确认）。
    ChangesRollback,
    GitShowLog,
    GitGoToRevision,
    /// 日志：编辑选中提交的说明。
    GitRewordCommit,
    /// 日志：转到选中提交的子提交。
    GitGoToChildCommit,
    /// 日志：转到选中提交的父提交（合并提交是第一个父提交）。
    GitGoToParentCommit,
    /// 在只读标签中打开 Git 操作的输出。
    GitShowOutput,
    /// 用设置的模型生成提交信息；正在生成时取消。
    GitGenerateCommitMessage,
    /// 克隆仓库。
    GitClone,
    /// 在当前目录中初始化仓库。
    GitInit,
    /// 打开提交视图并展开位置选择器。
    GitSwitchRepository,
    GitAddRepository,
    GitSwitchWorktree,
    GitNewWorktree,
    /// 展开分支选择器（提交视图里从分支行，否则从状态栏）。
    GitSwitchBranch,
    /// 打开新建分支的对话框（从当前分支）。
    GitNewBranch,
    /// 获取远程仓库的更新。
    GitFetch,
    /// 拉取当前分支的上游。
    GitPull,
    /// 拉取当前分支的上游并变基。
    GitPullRebase,
    /// 打开拉取对话框：选远程和分支拉取到当前分支。
    GitPullFrom,
    /// 推送当前分支（没有上游时推上去并设为上游）。
    GitPush,
    /// 打开推送对话框：选远程和目标分支推送。
    GitPushTo,
    /// 和上游同步：先拉取再推送。
    GitSync,
    /// 储藏工作区里的更改（输入说明）。
    GitStash,
    /// 把全部更改加入暂存区，未跟踪的文件除外。
    GitStageAll,
    /// 把暂存区中的全部内容移出暂存区。
    GitUnstageAll,
    /// 把当前文件的更改加入暂存区。
    GitStageFile,
    GitFileHistory,
    /// 将当前文件与指定分支或标签中的版本比较。
    GitCompareWithBranch,
    /// 当前文件中选中的几行的历史。
    GitSelectionHistory,
    GitBlame,
    ShowCommit,
    GitRevertChange,
    ToggleTerminal,
    /// 显示或隐藏终端面板，与焦点位置无关。
    ToggleTerminalPanel,
    /// 展开或收起另一侧的停靠面板。
    ToggleOtherTerminalPanel,
    /// 启用终端模块；模块关闭时列出，使内置终端可以从命令面板找到。
    EnableTerminal,
    /// 运行当前选中的配置；运行中时重新运行。
    RunConfiguration,
    /// 在终端中运行当前标签的文件（见 `App::run_active_file`）。
    RunCurrentFile,
    /// 选择运行按钮和新建的终端使用的 Python 解释器（见 `App::open_python_picker`）。
    SelectPythonInterpreter,
    /// 停止当前选中的配置。
    StopConfiguration,
    /// 打开运行配置文件。
    EditRunConfigurations,
    /// 发送 `.http` 文件中光标所在的请求（见 `App::send_http_request`）。
    SendHttpRequest,
    ClearTerminal,
    /// 复制终端的选区。
    TerminalCopy,
    /// 把剪贴板粘贴到终端（见 `App::terminal_paste`）。
    TerminalPaste,
    NewTerminal,
    /// 在当前编辑器窗格新建终端，不打开终端面板（见 `App::new_editor_terminal`）。
    NewEditorTerminal,
    CloseTerminal,
    NextTerminal,
    PreviousTerminal,
    SplitTerminal,
    /// 终端：把正在看的标签移到正在用的一栏后面新加的一栏（见 `App::move_terminal_to_new_group`）。
    MoveTerminalToGroup,
    /// 将终端标签移到另一侧的停靠面板。
    MoveTerminalToOtherDock,
    /// 把当前终端标签移到编辑区，保留运行中的程序。
    MoveTerminalToEditor,
    /// 把编辑区中的终端标签移回终端面板。
    MoveTerminalToPanel,
    NextTerminalPane,
    PreviousTerminalPane,
    FocusTerminal1,
    FocusTerminal2,
    FocusTerminal3,
    FocusTerminal4,
    FocusTerminal5,
    FocusTerminal6,
    FocusTerminal7,
    FocusTerminal8,
    FocusTerminal9,
    FindInTerminal,
    MaximizeTerminal,
    /// 把终端翻到回滚缓冲的最上面。
    ScrollTerminalTop,
    /// 把终端翻回最新的输出。
    ScrollTerminalBottom,
    ToggleTerminalPosition,
    InstallShellCommand,
    UninstallShellCommand,
    RenameTerminal,
    PreviousCommand,
    NextCommand,
    FoldOutput,
    UnfoldOutput,
    NextError,
    PreviousError,
    SendToTerminal,
}

/// 可选模块。
///
/// 属于模块的命令只在模块开着时出现在命令面板里、响应快捷键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    /// Git 模块。
    Git,
    /// 终端模块。
    Terminal,
    /// 远程模块。
    Remote,
    /// 语言服务器模块。
    Lsp,
}

impl Action {
    /// 按显示顺序聚焦第 1 至第 9 个终端的命令，供数字键绑定和编号查询共用。
    pub const TERMINAL_FOCUS: [Self; 9] = [
        Self::FocusTerminal1,
        Self::FocusTerminal2,
        Self::FocusTerminal3,
        Self::FocusTerminal4,
        Self::FocusTerminal5,
        Self::FocusTerminal6,
        Self::FocusTerminal7,
        Self::FocusTerminal8,
        Self::FocusTerminal9,
    ];

    /// 按顺序切到编辑区第 1 至第 9 个标签页的命令，供数字键绑定和编号查询共用。
    pub const TAB_FOCUS: [Self; 9] = [
        Self::FocusTab1,
        Self::FocusTab2,
        Self::FocusTab3,
        Self::FocusTab4,
        Self::FocusTab5,
        Self::FocusTab6,
        Self::FocusTab7,
        Self::FocusTab8,
        Self::FocusTab9,
    ];

    /// 返回切换标签页命令的标签下标（从 0 起），其他命令返回 `None`。
    pub fn tab_index(self) -> Option<usize> {
        Self::TAB_FOCUS.iter().position(|action| *action == self)
    }

    /// 返回终端聚焦命令的标签下标（从 0 起），其他命令返回 `None`。
    pub fn terminal_index(self) -> Option<usize> {
        Self::TERMINAL_FOCUS
            .iter()
            .position(|action| *action == self)
    }

    /// 返回命令在当前界面语言中的名称，命令面板、「快捷键」页和菜单都使用它。
    pub fn title(self) -> &'static str {
        use Action::*;
        match self {
            ShowCommands => t!("cmd-show-commands"),
            QuickOpen => t!("cmd-quick-open"),
            GoToSymbol => t!("cmd-go-to-symbol"),
            GoToLine => t!("cmd-go-to-line"),
            GoToDefinition => t!("cmd-go-to-definition"),
            OpenLink => t!("cmd-open-link"),
            FindReferences => t!("cmd-find-references"),
            GoBack => t!("cmd-go-back"),
            GoForward => t!("cmd-go-forward"),
            Settings => t!("cmd-settings"),
            ExportSettings => t!("cmd-export-settings"),
            ImportSettings => t!("cmd-import-settings"),
            ReleaseNotes => t!("cmd-release-notes"),
            RecentNotices => t!("cmd-recent-notices"),
            KeyboardShortcuts => t!("cmd-keyboard-shortcuts"),
            RecordKeys => t!("cmd-record-keys"),
            NewFile => t!("cmd-new-file"),
            NewWindow => t!("cmd-new-window"),
            ReloadFromDisk => t!("cmd-reload-from-disk"),
            OpenFile => t!("cmd-open-file"),
            OpenFolder => t!("cmd-open-folder"),
            AddFolder => t!("cmd-add-folder"),
            SaveProjectAs => t!("cmd-save-project-as"),
            OpenProject => t!("cmd-open-project"),
            RemoteConnect => t!("cmd-remote-connect"),
            RemoteDisconnect => t!("cmd-remote-disconnect"),
            OpenRecent => t!("cmd-open-recent"),
            ClearRecent => t!("cmd-clear-recent"),
            OpenRecentFile => t!("cmd-open-recent-file"),
            Save => t!("cmd-save"),
            SaveAs => t!("cmd-save-as"),
            CloseTab => t!("cmd-close-tab"),
            CloseOtherTabs => t!("cmd-close-other-tabs"),
            CloseAllTabs => t!("cmd-close-all-tabs"),
            ReopenClosed => t!("cmd-reopen-closed"),
            NextTab => t!("cmd-next-tab"),
            PreviousTab => t!("cmd-previous-tab"),
            FocusTab1 => t!("cmd-tab-1"),
            FocusTab2 => t!("cmd-tab-2"),
            FocusTab3 => t!("cmd-tab-3"),
            FocusTab4 => t!("cmd-tab-4"),
            FocusTab5 => t!("cmd-tab-5"),
            FocusTab6 => t!("cmd-tab-6"),
            FocusTab7 => t!("cmd-tab-7"),
            FocusTab8 => t!("cmd-tab-8"),
            FocusTab9 => t!("cmd-tab-9"),
            SwitchTab => t!("cmd-switch-tab"),
            SwitchTabBack => t!("cmd-switch-tab-back"),
            SplitRight => t!("cmd-split-right"),
            SplitDown => t!("cmd-split-down"),
            MoveToSplitRight => t!("cmd-move-to-split-right"),
            MoveToSplitDown => t!("cmd-move-to-split-down"),
            MoveToNewWindow => t!("cmd-move-to-new-window"),
            Unsplit => t!("cmd-unsplit"),
            NextPane => t!("cmd-next-pane"),
            PreviousPane => t!("cmd-previous-pane"),
            ToggleExpandedPane => t!("cmd-toggle-expanded-pane"),
            CloseFolder => t!("cmd-close-folder"),
            CloseWindow => t!("cmd-close-window"),
            CopyPath => t!("cmd-copy-path"),
            CopyRelativePath => t!("cmd-copy-relative-path"),
            CopyFileName => t!("cmd-copy-file-name"),
            CopyAsPrompt => t!("menu-copy-as-prompt"),
            CopyReference => t!("cmd-copy-reference"),
            CopyAbsoluteReference => t!("cmd-copy-absolute-reference"),
            RevealInFinder => crate::system::reveal_label(),
            CopyActivePath => t!("cmd-copy-active-path"),
            CopyKeyPath => t!("cmd-copy-key-path"),
            OpenInTerminal => t!("cmd-open-in-terminal"),
            RevealActiveFile => {
                if cfg!(target_os = "macos") {
                    t!("cmd-reveal-active-file-in-finder")
                } else {
                    t!("cmd-reveal-active-file-in-folder")
                }
            }
            RevealActiveInTree => t!("cmd-reveal-active-file-in-tree"),
            Restart => t!("cmd-restart"),
            Quit => t!("cmd-quit"),
            Undo => t!("cmd-undo"),
            Redo => t!("cmd-redo"),
            Cut => t!("cmd-cut"),
            Copy => t!("cmd-copy"),
            Paste => t!("cmd-paste"),
            SelectAll => t!("cmd-select-all"),
            ToggleComment => t!("cmd-toggle-comment"),
            MarkdownBold => t!("cmd-markdown-bold"),
            MarkdownItalic => t!("cmd-markdown-italic"),
            MarkdownCode => t!("cmd-markdown-code"),
            MarkdownStrikethrough => t!("cmd-markdown-strikethrough"),
            MarkdownHighlight => t!("cmd-markdown-highlight"),
            MarkdownHeading1 => t!("cmd-markdown-heading-1"),
            MarkdownHeading2 => t!("cmd-markdown-heading-2"),
            MarkdownHeading3 => t!("cmd-markdown-heading-3"),
            MarkdownHeading4 => t!("cmd-markdown-heading-4"),
            MarkdownHeading5 => t!("cmd-markdown-heading-5"),
            MarkdownHeading6 => t!("cmd-markdown-heading-6"),
            MarkdownParagraph => t!("cmd-markdown-paragraph"),
            MarkdownQuote => t!("cmd-markdown-quote"),
            MarkdownOrderedList => t!("cmd-markdown-ordered-list"),
            MarkdownBulletList => t!("cmd-markdown-bullet-list"),
            MarkdownCodeBlock => t!("cmd-markdown-code-block"),
            MarkdownMathBlock => t!("cmd-markdown-math-block"),
            MarkdownTable => t!("cmd-markdown-table"),
            MarkdownLink => t!("cmd-markdown-link"),
            MarkdownImage => t!("cmd-markdown-image"),
            MarkdownFocusMode => t!("cmd-markdown-focus-mode"),
            MarkdownTypewriterMode => t!("cmd-markdown-typewriter-mode"),
            MarkdownPastePlain => t!("cmd-markdown-paste-plain"),
            DeleteLine => t!("cmd-delete-line"),
            DeleteAllLeft => t!("cmd-delete-all-left"),
            CursorLeft => t!("cmd-cursor-left"),
            CursorRight => t!("cmd-cursor-right"),
            CursorUp => t!("cmd-cursor-up"),
            CursorDown => t!("cmd-cursor-down"),
            CursorHome => t!("cmd-cursor-home"),
            CursorEnd => t!("cmd-cursor-end"),
            CursorLineStart => t!("cmd-cursor-line-start"),
            CursorLineEnd => t!("cmd-cursor-line-end"),
            DeleteLeft => t!("cmd-delete-left"),
            DeleteRight => t!("cmd-delete-right"),
            DeleteAllRight => t!("cmd-delete-all-right"),
            CutToLineEnd => t!("cmd-cut-to-line-end"),
            TransposeLetters => t!("cmd-transpose-letters"),
            InsertLineBreak => t!("cmd-insert-line-break"),
            InsertLineBelow => t!("cmd-insert-line-below"),
            InsertLineAbove => t!("cmd-insert-line-above"),
            ScrollToCenter => t!("cmd-scroll-to-center"),
            IndentLines => t!("cmd-indent-lines"),
            OutdentLines => t!("cmd-outdent-lines"),
            MoveLinesUp => t!("cmd-move-lines-up"),
            MoveLinesDown => t!("cmd-move-lines-down"),
            CopyLinesUp => t!("cmd-copy-lines-up"),
            CopyLinesDown => t!("cmd-copy-lines-down"),
            JoinLines => t!("cmd-join-lines"),
            ExpandSelection => t!("cmd-expand-selection"),
            ShrinkSelection => t!("cmd-shrink-selection"),
            AddCursorAbove => t!("cmd-add-cursor-above"),
            AddCursorBelow => t!("cmd-add-cursor-below"),
            AddNextOccurrence => t!("cmd-add-next-occurrence"),
            SkipToNextOccurrence => t!("cmd-skip-to-next-occurrence"),
            SelectAllOccurrences => t!("cmd-select-all-occurrences"),
            RemoveSecondaryCursors => t!("cmd-remove-secondary-cursors"),
            AddCursorsToLineEnds => t!("cmd-add-cursors-to-line-ends"),
            CursorUndo => t!("cmd-cursor-undo"),
            CursorRedo => t!("cmd-cursor-redo"),
            ColumnSelectUp => t!("cmd-column-select-up"),
            ColumnSelectDown => t!("cmd-column-select-down"),
            ColumnSelectLeft => t!("cmd-column-select-left"),
            ColumnSelectRight => t!("cmd-column-select-right"),
            JumpToBracket => t!("cmd-jump-to-bracket"),
            TransformToUppercase => t!("cmd-transform-to-uppercase"),
            TransformToLowercase => t!("cmd-transform-to-lowercase"),
            TransformToTitlecase => t!("cmd-transform-to-titlecase"),
            SortLinesAscending => t!("cmd-sort-lines-ascending"),
            SortLinesDescending => t!("cmd-sort-lines-descending"),
            TrimTrailingWhitespace => t!("cmd-trim-trailing-whitespace"),
            UnescapeUnicode => t!("cmd-unescape-unicode"),
            EscapeUnicode => t!("cmd-escape-unicode"),
            PrettyPrintJson => t!("cmd-pretty-print-json"),
            MinifyJson => t!("cmd-minify-json"),
            IndentUsingSpaces => t!("cmd-indent-using-spaces"),
            IndentUsingTabs => t!("cmd-indent-using-tabs"),
            ConvertIndentationToSpaces => t!("cmd-convert-indentation-to-spaces"),
            ConvertIndentationToTabs => t!("cmd-convert-indentation-to-tabs"),
            DetectIndentation => t!("cmd-detect-indentation"),
            ChangeEndOfLine => t!("cmd-change-end-of-line"),
            ChangeLanguageMode => t!("cmd-change-language-mode"),
            Fold => t!("cmd-fold"),
            Unfold => t!("cmd-unfold"),
            ToggleFold => t!("cmd-toggle-fold"),
            FoldRecursively => t!("cmd-fold-recursively"),
            UnfoldRecursively => t!("cmd-unfold-recursively"),
            FoldAll => t!("cmd-fold-all"),
            UnfoldAll => t!("cmd-unfold-all"),
            FoldLevel1 => t!("cmd-fold-level-1"),
            FoldLevel2 => t!("cmd-fold-level-2"),
            FoldLevel3 => t!("cmd-fold-level-3"),
            FoldLevel4 => t!("cmd-fold-level-4"),
            FoldLevel5 => t!("cmd-fold-level-5"),
            FoldLevel6 => t!("cmd-fold-level-6"),
            FoldLevel7 => t!("cmd-fold-level-7"),
            ToggleBookmark => t!("cmd-toggle-bookmark"),
            NextBookmark => t!("cmd-next-bookmark"),
            PreviousBookmark => t!("cmd-previous-bookmark"),
            ListBookmarks => t!("cmd-list-bookmarks"),
            ClearBookmarks => t!("cmd-clear-bookmarks"),
            Format => t!("cmd-format"),
            FormatSelection => t!("cmd-format-selection"),
            Fix => t!("cmd-fix"),
            CompareWithClipboard => t!("cmd-compare-with-clipboard"),
            CompareWithSaved => t!("cmd-compare-with-saved"),
            Find => t!("cmd-find"),
            Replace => t!("cmd-replace"),
            FindNext => t!("cmd-find-next"),
            FindPrevious => t!("cmd-find-previous"),
            HighlightWord => t!("cmd-highlight-word"),
            ClearWordHighlights => t!("cmd-clear-word-highlights"),
            ReplaceOne => t!("cmd-replace-one"),
            ReplaceAll => t!("cmd-replace-all"),
            SelectAllMatches => t!("cmd-select-all-matches"),
            ToggleCase => t!("cmd-toggle-case"),
            ToggleWord => t!("cmd-toggle-word"),
            ToggleRegex => t!("cmd-toggle-regex"),
            FilterLines => t!("cmd-filter-lines"),
            FindInFiles => t!("cmd-find-in-files"),
            OpenSearchDialog => t!("cmd-open-search-dialog"),
            ReplaceInFiles => t!("cmd-replace-in-files"),
            ReplaceAllInFiles => t!("cmd-replace-all-in-files"),
            NextResult => t!("cmd-next-result"),
            PreviousResult => t!("cmd-previous-result"),
            RenameFile => t!("cmd-rename-file"),
            DeleteFile => t!("cmd-delete-file"),
            DeleteFilePermanently => t!("cmd-delete-file-permanently"),
            OpenSelected => t!("cmd-open-selected"),
            PreviewSelected => t!("cmd-preview-selected"),
            FindInFolder => t!("cmd-find-in-folder"),
            ToggleSidebar => t!("cmd-toggle-sidebar"),
            FocusSidebar => t!("cmd-focus-sidebar"),
            ShowFiles => t!("cmd-show-files"),
            ShowOutline => t!("cmd-show-outline"),
            IncreaseFontSize => t!("cmd-increase-font-size"),
            DecreaseFontSize => t!("cmd-decrease-font-size"),
            ResetFontSize => t!("cmd-reset-font-size"),
            ZoomIn => t!("cmd-zoom-in"),
            ZoomOut => t!("cmd-zoom-out"),
            ResetZoom => t!("cmd-reset-zoom"),
            ToggleFullScreen => t!("cmd-toggle-full-screen"),
            ToggleAlwaysOnTop => t!("cmd-toggle-always-on-top"),
            ThemeAuto => t!("cmd-theme-auto"),
            ThemeLight => t!("cmd-theme-light"),
            ThemeDark => t!("cmd-theme-dark"),
            ToggleStickyScroll => t!("cmd-toggle-sticky-scroll"),
            ToggleVimMode => t!("cmd-toggle-vim-mode"),
            ToggleWordWrap => t!("cmd-toggle-word-wrap"),
            ToggleMinimap => t!("cmd-toggle-minimap"),
            ToggleLineNumbers => t!("cmd-toggle-line-numbers"),
            ToggleStatusBar => t!("cmd-toggle-status-bar"),
            ToggleWhitespace => t!("cmd-toggle-whitespace"),
            LspStart => t!("cmd-lsp-start"),
            LspStop => t!("cmd-lsp-stop"),
            LspRestart => t!("cmd-lsp-restart"),
            LspNextProblem => t!("cmd-lsp-next-problem"),
            LspPreviousProblem => t!("cmd-lsp-previous-problem"),
            LspHover => t!("cmd-lsp-hover"),
            LspComplete => t!("cmd-lsp-complete"),
            LspCodeActions => t!("cmd-lsp-code-actions"),
            LspRename => t!("cmd-lsp-rename"),
            NextDifference => t!("cmd-next-difference"),
            PreviousDifference => t!("cmd-previous-difference"),
            DiffCopyToLeft => t!("cmd-diff-copy-to-left"),
            DiffCopyToRight => t!("cmd-diff-copy-to-right"),
            NextDiffFile => t!("cmd-next-diff-file"),
            PreviousDiffFile => t!("cmd-previous-diff-file"),
            ToggleDiffLayout => t!("cmd-toggle-diff-layout"),
            GitShowChanges => t!("cmd-git-show-changes"),
            GitShowAllChanges => t!("cmd-git-show-all-changes"),
            GitToggleCombinedDiff => t!("cmd-git-toggle-combined-diff"),
            ChangesShowDiff => t!("cmd-changes-show-diff"),
            ChangesOpenSource => t!("cmd-changes-open-source"),
            ChangesRollback => t!("cmd-changes-rollback"),
            GitShowLog => t!("cmd-git-show-log"),
            GitGoToRevision => t!("cmd-git-go-to-revision"),
            GitRewordCommit => t!("cmd-git-reword-commit"),
            GitGoToChildCommit => t!("cmd-git-go-to-child-commit"),
            GitGoToParentCommit => t!("cmd-git-go-to-parent-commit"),
            GitShowOutput => t!("cmd-git-show-output"),
            GitGenerateCommitMessage => t!("cmd-git-generate-commit-message"),
            GitClone => t!("cmd-git-clone"),
            GitInit => t!("cmd-git-init"),
            GitSwitchRepository => t!("cmd-git-switch-repository"),
            GitAddRepository => t!("cmd-git-add-repository"),
            GitSwitchWorktree => t!("cmd-git-switch-worktree"),
            GitNewWorktree => t!("cmd-git-new-worktree"),
            GitSwitchBranch => t!("cmd-git-switch-branch"),
            GitNewBranch => t!("cmd-git-new-branch"),
            GitFetch => t!("cmd-git-fetch"),
            GitPull => t!("cmd-git-pull"),
            GitPullRebase => t!("cmd-git-pull-rebase"),
            GitPullFrom => t!("cmd-git-pull-from"),
            GitPush => t!("cmd-git-push"),
            GitPushTo => t!("cmd-git-push-to"),
            GitSync => t!("cmd-git-sync"),
            GitStash => t!("cmd-git-stash"),
            GitStageAll => t!("cmd-git-stage-all"),
            GitUnstageAll => t!("cmd-git-unstage-all"),
            GitStageFile => t!("cmd-git-stage-file"),
            GitFileHistory => t!("cmd-git-file-history"),
            GitCompareWithBranch => t!("cmd-git-compare-with-branch"),
            GitSelectionHistory => t!("cmd-git-selection-history"),
            GitBlame => t!("cmd-git-blame"),
            ShowCommit => t!("cmd-show-commit"),
            GitRevertChange => t!("cmd-git-revert-change"),
            ToggleTerminal => t!("cmd-toggle-terminal"),
            ToggleTerminalPanel => t!("cmd-toggle-terminal-panel"),
            ToggleOtherTerminalPanel => t!("cmd-toggle-other-terminal-panel"),
            EnableTerminal => t!("cmd-enable-terminal"),
            RunConfiguration => t!("cmd-run-configuration"),
            RunCurrentFile => t!("cmd-run-current-file"),
            SelectPythonInterpreter => t!("cmd-select-python-interpreter"),
            SendHttpRequest => t!("cmd-send-http-request"),
            StopConfiguration => t!("cmd-stop-configuration"),
            EditRunConfigurations => t!("cmd-edit-run-configurations"),
            ClearTerminal => t!("cmd-clear-terminal"),
            TerminalCopy => t!("cmd-terminal-copy"),
            TerminalPaste => t!("cmd-terminal-paste"),
            NewTerminal => t!("cmd-new-terminal"),
            NewEditorTerminal => t!("cmd-new-editor-terminal"),
            CloseTerminal => t!("cmd-close-terminal"),
            NextTerminal => t!("cmd-next-terminal"),
            PreviousTerminal => t!("cmd-previous-terminal"),
            SplitTerminal => t!("cmd-split-terminal"),
            MoveTerminalToGroup => t!("cmd-move-terminal-to-group"),
            MoveTerminalToOtherDock => t!("cmd-move-terminal-to-other-dock"),
            MoveTerminalToEditor => t!("cmd-move-terminal-to-editor"),
            MoveTerminalToPanel => t!("cmd-move-terminal-to-panel"),
            NextTerminalPane => t!("cmd-next-terminal-pane"),
            PreviousTerminalPane => t!("cmd-previous-terminal-pane"),
            FocusTerminal1 => t!("cmd-terminal-1"),
            FocusTerminal2 => t!("cmd-terminal-2"),
            FocusTerminal3 => t!("cmd-terminal-3"),
            FocusTerminal4 => t!("cmd-terminal-4"),
            FocusTerminal5 => t!("cmd-terminal-5"),
            FocusTerminal6 => t!("cmd-terminal-6"),
            FocusTerminal7 => t!("cmd-terminal-7"),
            FocusTerminal8 => t!("cmd-terminal-8"),
            FocusTerminal9 => t!("cmd-terminal-9"),
            FindInTerminal => t!("cmd-find-in-terminal"),
            MaximizeTerminal => t!("cmd-maximize-terminal"),
            ScrollTerminalTop => t!("cmd-scroll-terminal-top"),
            ScrollTerminalBottom => t!("cmd-scroll-terminal-bottom"),
            ToggleTerminalPosition => t!("cmd-toggle-terminal-position"),
            InstallShellCommand => t!("cmd-install-shell-command"),
            UninstallShellCommand => t!("cmd-uninstall-shell-command"),
            RenameTerminal => t!("cmd-rename-terminal"),
            PreviousCommand => t!("cmd-previous-command"),
            NextCommand => t!("cmd-next-command"),
            FoldOutput => t!("cmd-fold-output"),
            UnfoldOutput => t!("cmd-unfold-output"),
            NextError => t!("cmd-next-error"),
            PreviousError => t!("cmd-previous-error"),
            SendToTerminal => t!("cmd-send-to-terminal"),
            TogglePreview => t!("cmd-toggle-preview"),
            ShowPreviewSource => t!("cmd-show-preview-source"),
            ShowPreviewSplit => t!("cmd-show-preview-split"),
            ShowPreviewOnly => t!("cmd-show-preview-only"),
            ToggleReadOnly => t!("cmd-toggle-read-only"),
            ToggleReadOnlyAll => t!("cmd-toggle-read-only-all"),
        }
    }

    /// 返回命令在配置文件中的名字：变体名，首字母小写（如 `quickOpen`）。
    pub fn id(self) -> String {
        let name = format!("{self:?}");
        let mut chars = name.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_ascii_lowercase().to_string() + chars.as_str()
        })
    }

    /// 按配置文件中的名字 `id` 返回命令；不认识时返回 `None`。
    pub fn from_id(id: &str) -> Option<Action> {
        ACTIONS.iter().copied().find(|action| action.id() == id)
    }

    /// 返回没有预设快捷键时，自定义绑定的生效范围。
    pub(crate) fn unbound_scope(self) -> super::When {
        match self {
            Self::CopyAsPrompt => super::When::Tree,
            Self::DiffCopyToLeft | Self::DiffCopyToRight => super::When::Editor,
            _ => super::When::Global,
        }
    }

    /// 返回命令所属的分组。
    pub fn group(self) -> Group {
        use Action::*;
        match self {
            ShowCommands
            | QuickOpen
            | GoToSymbol
            | GoToLine
            | GoToDefinition
            | OpenLink
            | FindReferences
            | GoBack
            | GoForward
            | Settings
            | ExportSettings
            | ImportSettings
            | ReleaseNotes
            | RecentNotices
            | KeyboardShortcuts
            | RecordKeys
            | InstallShellCommand
            | UninstallShellCommand => Group::General,
            NewFile | OpenFile | OpenFolder | OpenProject | AddFolder | SaveProjectAs
            | RemoteConnect | RemoteDisconnect | Save | SaveAs | CloseTab | CloseOtherTabs
            | CloseAllTabs | ReopenClosed | NextTab | PreviousTab | FocusTab1 | FocusTab2
            | FocusTab3 | FocusTab4 | FocusTab5 | FocusTab6 | FocusTab7 | FocusTab8 | FocusTab9
            | SwitchTab | SwitchTabBack | CloseFolder | CloseWindow | CopyPath
            | CopyRelativePath | CopyFileName | CopyAsPrompt | RevealInFinder | CopyActivePath
            | CopyKeyPath | RevealActiveFile | RevealActiveInTree | OpenInTerminal | Quit => {
                Group::File
            }
            NewWindow
            | ReloadFromDisk
            | Restart
            | OpenRecent
            | ClearRecent
            | OpenRecentFile
            | CopyReference
            | CopyAbsoluteReference => Group::File,
            Undo
            | Redo
            | Cut
            | Copy
            | Paste
            | SelectAll
            | ToggleComment
            | MarkdownBold
            | MarkdownItalic
            | MarkdownCode
            | MarkdownStrikethrough
            | MarkdownHighlight
            | MarkdownHeading1
            | MarkdownHeading2
            | MarkdownHeading3
            | MarkdownHeading4
            | MarkdownHeading5
            | MarkdownHeading6
            | MarkdownParagraph
            | MarkdownQuote
            | MarkdownOrderedList
            | MarkdownBulletList
            | MarkdownCodeBlock
            | MarkdownMathBlock
            | MarkdownTable
            | MarkdownLink
            | MarkdownImage
            | MarkdownFocusMode
            | MarkdownTypewriterMode
            | MarkdownPastePlain
            | DeleteLine
            | DeleteAllLeft
            | CursorLeft
            | CursorRight
            | CursorUp
            | CursorDown
            | CursorHome
            | CursorEnd
            | CursorLineStart
            | CursorLineEnd
            | DeleteLeft
            | DeleteRight
            | DeleteAllRight
            | CutToLineEnd
            | TransposeLetters
            | InsertLineBreak
            | InsertLineBelow
            | InsertLineAbove
            | ScrollToCenter
            | IndentLines
            | OutdentLines
            | MoveLinesUp
            | MoveLinesDown
            | CopyLinesUp
            | CopyLinesDown
            | JoinLines
            | ExpandSelection
            | ShrinkSelection
            | AddCursorAbove
            | AddCursorBelow
            | AddNextOccurrence
            | SkipToNextOccurrence
            | SelectAllOccurrences
            | RemoveSecondaryCursors
            | AddCursorsToLineEnds
            | CursorUndo
            | CursorRedo
            | ColumnSelectUp
            | ColumnSelectDown
            | ColumnSelectLeft
            | ColumnSelectRight
            | JumpToBracket
            | TransformToUppercase
            | TransformToLowercase
            | TransformToTitlecase
            | SortLinesAscending
            | SortLinesDescending
            | TrimTrailingWhitespace
            | UnescapeUnicode
            | EscapeUnicode
            | PrettyPrintJson
            | MinifyJson
            | IndentUsingSpaces
            | IndentUsingTabs
            | ConvertIndentationToSpaces
            | ConvertIndentationToTabs
            | DetectIndentation
            | ChangeEndOfLine
            | ChangeLanguageMode
            | Fold
            | Unfold
            | ToggleFold
            | FoldRecursively
            | UnfoldRecursively
            | FoldAll
            | UnfoldAll
            | FoldLevel1
            | FoldLevel2
            | FoldLevel3
            | FoldLevel4
            | FoldLevel5
            | FoldLevel6
            | FoldLevel7
            | ToggleBookmark
            | NextBookmark
            | PreviousBookmark
            | ListBookmarks
            | ClearBookmarks
            | Format
            | FormatSelection
            | Fix
            | CompareWithClipboard
            | CompareWithSaved => Group::Edit,
            Find | Replace | FindNext | FindPrevious | HighlightWord | ClearWordHighlights
            | ReplaceOne | ReplaceAll | SelectAllMatches | ToggleCase | ToggleWord
            | ToggleRegex | FilterLines | FindInFiles | OpenSearchDialog | ReplaceInFiles
            | ReplaceAllInFiles | NextResult | PreviousResult => Group::Find,
            RenameFile
            | DeleteFile
            | DeleteFilePermanently
            | OpenSelected
            | PreviewSelected
            | FindInFolder => Group::Tree,
            ToggleSidebar
            | FocusSidebar
            | ShowFiles
            | ShowOutline
            | IncreaseFontSize
            | DecreaseFontSize
            | ResetFontSize
            | ZoomIn
            | ZoomOut
            | ResetZoom
            | ToggleFullScreen
            | ToggleAlwaysOnTop
            | ThemeAuto
            | ThemeLight
            | ThemeDark
            | ToggleStickyScroll
            | ToggleVimMode
            | ToggleWordWrap
            | ToggleMinimap
            | ToggleLineNumbers
            | ToggleStatusBar
            | ToggleWhitespace
            | TogglePreview
            | ShowPreviewSource
            | ShowPreviewSplit
            | ShowPreviewOnly
            | ToggleReadOnly
            | ToggleReadOnlyAll
            | LspStart
            | LspStop
            | LspRestart
            | LspNextProblem
            | LspPreviousProblem
            | LspHover
            | LspComplete
            | LspCodeActions
            | LspRename
            | NextDifference
            | PreviousDifference
            | DiffCopyToLeft
            | DiffCopyToRight
            | NextDiffFile
            | PreviousDiffFile
            | ToggleDiffLayout
            | GitShowChanges
            | GitShowAllChanges
            | GitToggleCombinedDiff
            | ChangesShowDiff
            | ChangesOpenSource
            | ChangesRollback
            | GitShowLog
            | GitGoToRevision
            | GitRewordCommit
            | GitGoToChildCommit
            | GitGoToParentCommit
            | GitShowOutput
            | GitGenerateCommitMessage
            | GitClone
            | GitInit
            | GitSwitchRepository
            | GitAddRepository
            | GitSwitchWorktree
            | GitNewWorktree
            | GitSwitchBranch
            | GitNewBranch
            | GitFetch
            | GitPull
            | GitPullRebase
            | GitPullFrom
            | GitPush
            | GitPushTo
            | GitSync
            | GitStash
            | GitStageAll
            | GitUnstageAll
            | GitStageFile
            | GitFileHistory
            | GitCompareWithBranch
            | GitSelectionHistory
            | GitBlame
            | ShowCommit
            | GitRevertChange
            | ToggleTerminal
            | ToggleTerminalPanel
            | ToggleOtherTerminalPanel
            | EnableTerminal
            | RunConfiguration
            | RunCurrentFile
            | SelectPythonInterpreter
            | StopConfiguration
            | EditRunConfigurations
            | SendHttpRequest
            | ClearTerminal
            | TerminalCopy
            | TerminalPaste
            | NewTerminal
            | NewEditorTerminal
            | CloseTerminal
            | NextTerminal
            | PreviousTerminal
            | SplitTerminal
            | MoveTerminalToGroup
            | MoveTerminalToOtherDock
            | MoveTerminalToEditor
            | MoveTerminalToPanel
            | NextTerminalPane
            | PreviousTerminalPane
            | FocusTerminal1
            | FocusTerminal2
            | FocusTerminal3
            | FocusTerminal4
            | FocusTerminal5
            | FocusTerminal6
            | FocusTerminal7
            | FocusTerminal8
            | FocusTerminal9
            | FindInTerminal
            | MaximizeTerminal
            | ScrollTerminalTop
            | ScrollTerminalBottom
            | ToggleTerminalPosition
            | RenameTerminal
            | PreviousCommand
            | NextCommand
            | FoldOutput
            | UnfoldOutput
            | NextError
            | PreviousError
            | SendToTerminal
            | SplitRight
            | SplitDown
            | MoveToSplitRight
            | MoveToSplitDown
            | MoveToNewWindow
            | Unsplit
            | NextPane
            | PreviousPane
            | ToggleExpandedPane => Group::View,
        }
    }

    /// 是否是在差异里导航的命令：跳到改动、切换文件。
    pub fn navigates_diff(self) -> bool {
        use Action::*;
        matches!(
            self,
            NextDifference | PreviousDifference | NextDiffFile | PreviousDiffFile
        )
    }

    /// 是否为只在编辑 Markdown 时可用的命令：行内格式、段落类型、插入块和链接，以及专注、
    /// 打字机模式。
    pub fn markdown_only(self) -> bool {
        use Action::*;
        matches!(
            self,
            MarkdownBold
                | MarkdownItalic
                | MarkdownCode
                | MarkdownStrikethrough
                | MarkdownHighlight
                | MarkdownHeading1
                | MarkdownHeading2
                | MarkdownHeading3
                | MarkdownHeading4
                | MarkdownHeading5
                | MarkdownHeading6
                | MarkdownParagraph
                | MarkdownQuote
                | MarkdownOrderedList
                | MarkdownBulletList
                | MarkdownCodeBlock
                | MarkdownMathBlock
                | MarkdownTable
                | MarkdownLink
                | MarkdownImage
                | MarkdownFocusMode
                | MarkdownTypewriterMode
                | MarkdownPastePlain
        )
    }

    /// 光标在差异标签右侧时，是否把命令交给右侧对应的源文档执行。
    ///
    /// 「编辑」分组的命令默认交给右侧，另加保存和「选中全部匹配」。不交的有：等同于方向键、删除键
    /// 的命令（照真的按键处理），只作用于视图的滚到中间、折叠与书签，改整份文件设置的缩进、换行符
    /// 和语言模式命令，以及另开差异的比较命令。
    pub fn edits_in_diff(self) -> bool {
        use Action::*;
        match self {
            Save | SelectAllMatches => true,
            Fold
            | Unfold
            | ToggleFold
            | FoldRecursively
            | UnfoldRecursively
            | FoldAll
            | UnfoldAll
            | FoldLevel1
            | FoldLevel2
            | FoldLevel3
            | FoldLevel4
            | FoldLevel5
            | FoldLevel6
            | FoldLevel7
            | ToggleBookmark
            | NextBookmark
            | PreviousBookmark
            | ListBookmarks
            | ClearBookmarks
            | IndentUsingSpaces
            | IndentUsingTabs
            | ConvertIndentationToSpaces
            | ConvertIndentationToTabs
            | DetectIndentation
            | ChangeEndOfLine
            | ChangeLanguageMode
            | CompareWithClipboard
            | CompareWithSaved
            | CursorLeft
            | CursorRight
            | CursorUp
            | CursorDown
            | CursorHome
            | CursorEnd
            | DeleteLeft
            | DeleteRight
            | ScrollToCenter
            | MarkdownBold
            | MarkdownItalic
            | MarkdownCode
            | MarkdownStrikethrough
            | MarkdownHighlight
            | MarkdownHeading1
            | MarkdownHeading2
            | MarkdownHeading3
            | MarkdownHeading4
            | MarkdownHeading5
            | MarkdownHeading6
            | MarkdownParagraph
            | MarkdownQuote
            | MarkdownOrderedList
            | MarkdownBulletList
            | MarkdownCodeBlock
            | MarkdownMathBlock
            | MarkdownTable
            | MarkdownLink
            | MarkdownImage
            | MarkdownFocusMode
            | MarkdownTypewriterMode
            | MarkdownPastePlain => false,
            _ => self.group() == Group::Edit,
        }
    }

    /// 焦点在终端里时，带 ⌘ 的全局快捷键是否还作用于这个命令。
    ///
    /// 编辑和查找的命令针对编辑区里的文档，在终端里按下不能改到看不见的文档，交给终端
    /// （粘贴由终端自己处理；复制、全选在终端里另有绑定）。按最近使用切换标签页的两个方向都
    /// 交给终端：其默认键单按 `Ctrl`，正向本来就交给终端程序。
    pub fn reaches_terminal(self) -> bool {
        let switch = matches!(self, Action::SwitchTab | Action::SwitchTabBack);
        self == Action::Paste || !switch && !matches!(self.group(), Group::Edit | Group::Find)
    }

    /// 命令属于哪个可选模块；不属于任何模块的命令总是可用。
    pub fn module(self) -> Option<Module> {
        match self {
            Action::GitShowChanges
            | Action::GitShowAllChanges
            | Action::GitToggleCombinedDiff
            | Action::ChangesShowDiff
            | Action::ChangesOpenSource
            | Action::ChangesRollback
            | Action::GitShowLog
            | Action::GitGoToRevision
            | Action::GitRewordCommit
            | Action::GitGoToChildCommit
            | Action::GitGoToParentCommit
            | Action::GitShowOutput
            | Action::GitGenerateCommitMessage
            | Action::GitClone
            | Action::GitInit
            | Action::GitSwitchRepository
            | Action::GitAddRepository
            | Action::GitSwitchWorktree
            | Action::GitNewWorktree
            | Action::GitSwitchBranch
            | Action::GitNewBranch
            | Action::GitFetch
            | Action::GitPull
            | Action::GitPullRebase
            | Action::GitPullFrom
            | Action::GitPush
            | Action::GitPushTo
            | Action::GitSync
            | Action::GitStash
            | Action::GitStageAll
            | Action::GitUnstageAll
            | Action::GitStageFile
            | Action::GitFileHistory
            | Action::GitCompareWithBranch
            | Action::GitSelectionHistory
            | Action::GitBlame
            | Action::ShowCommit
            | Action::GitRevertChange => Some(Module::Git),
            Action::ToggleTerminal
            | Action::ToggleTerminalPanel
            | Action::ToggleOtherTerminalPanel
            | Action::RunConfiguration
            | Action::RunCurrentFile
            | Action::SelectPythonInterpreter
            | Action::StopConfiguration
            | Action::EditRunConfigurations
            | Action::ClearTerminal
            | Action::TerminalCopy
            | Action::TerminalPaste
            | Action::NewTerminal
            | Action::NewEditorTerminal
            | Action::CloseTerminal
            | Action::NextTerminal
            | Action::PreviousTerminal
            | Action::SplitTerminal
            | Action::MoveTerminalToGroup
            | Action::MoveTerminalToOtherDock
            | Action::MoveTerminalToEditor
            | Action::MoveTerminalToPanel
            | Action::NextTerminalPane
            | Action::PreviousTerminalPane
            | Action::FocusTerminal1
            | Action::FocusTerminal2
            | Action::FocusTerminal3
            | Action::FocusTerminal4
            | Action::FocusTerminal5
            | Action::FocusTerminal6
            | Action::FocusTerminal7
            | Action::FocusTerminal8
            | Action::FocusTerminal9
            | Action::FindInTerminal
            | Action::MaximizeTerminal
            | Action::ScrollTerminalTop
            | Action::ScrollTerminalBottom
            | Action::ToggleTerminalPosition
            | Action::RenameTerminal
            | Action::PreviousCommand
            | Action::NextCommand
            | Action::FoldOutput
            | Action::UnfoldOutput
            | Action::NextError
            | Action::PreviousError
            | Action::SendToTerminal => Some(Module::Terminal),
            Action::RemoteConnect | Action::RemoteDisconnect => Some(Module::Remote),
            Action::LspStart
            | Action::LspStop
            | Action::LspRestart
            | Action::LspNextProblem
            | Action::LspPreviousProblem
            | Action::LspHover
            | Action::LspComplete
            | Action::LspCodeActions
            | Action::LspRename => Some(Module::Lsp),
            _ => None,
        }
    }

    /// 是否在命令面板中列出。
    ///
    /// 不列出的命令：命令面板自身（`ShowCommands`）、`RecordKeys`、剪贴板命令、`Quit`、等同于
    /// 方向键和删除键的命令，以及
    /// 只在特定位置有意义、离开该位置就无法执行的命令（文件树中选中的项、查找条和搜索面板的
    /// 开关与翻页）。
    pub fn in_palette(self) -> bool {
        use Action::*;
        !matches!(
            self,
            ShowCommands
                | RecordKeys
                | Cut
                | Copy
                | Paste
                | TerminalCopy
                | TerminalPaste
                | FindNext
                | FindPrevious
                | ReplaceOne
                | ReplaceAll
                | SelectAllMatches
                | ColumnSelectUp
                | ColumnSelectDown
                | ColumnSelectLeft
                | ColumnSelectRight
                | CursorLeft
                | CursorRight
                | CursorUp
                | CursorDown
                | CursorHome
                | CursorEnd
                | CursorLineStart
                | CursorLineEnd
                | DeleteLeft
                | DeleteRight
                | ToggleCase
                | ToggleWord
                | ToggleRegex
                | ReplaceAllInFiles
                | NextResult
                | PreviousResult
                | CopyAsPrompt
                | RenameFile
                | DeleteFile
                | DeleteFilePermanently
                | OpenSelected
                | PreviewSelected
                | FindInFolder
                | Quit
        )
    }
}
