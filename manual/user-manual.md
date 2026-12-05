# Winc User Manual

English | [简体中文](user-manual.zh-CN.md) · [Back to README](../README.md)

This manual explains how to use Winc to edit files, write documents, work with a project, review
changes, and run commands. You do not need to build Winc or know Rust to follow it.

Checked on December 5, 2026 against the `dev` version identified as 0.2.441. A packaged release
may not yet contain every feature described here. Check your version in **Settings → About** and
click the version number to copy it. Unmerged proposals are not included in this manual.

## Contents

- [Install and update](#install-and-update)
- [Your first five minutes](#your-first-five-minutes)
- [Find your way around](#find-your-way-around)
- [Files, folders, and projects](#files-folders-and-projects)
- [Save and recover your work](#save-and-recover-your-work)
- [Edit and navigate text](#edit-and-navigate-text)
- [Find and replace](#find-and-replace)
- [Write Markdown and preview documents](#write-markdown-and-preview-documents)
- [Review and commit with Git](#review-and-commit-with-git)
- [Use the terminal and run configurations](#use-the-terminal-and-run-configurations)
- [Work over SSH or in WSL](#work-over-ssh-or-in-wsl)
- [Format code and use language servers](#format-code-and-use-language-servers)
- [Personalize Winc](#personalize-winc)
- [Use the command line](#use-the-command-line)
- [Troubleshooting](#troubleshooting)
- [Get help](#get-help)

## Install and update

Choose a package for your operating system and processor from the
[download page](https://winc.si/downloads). Previous versions are available in
[GitHub Releases](https://github.com/DEEIX-AI/Winc/releases).

| System | Requirements | Start here |
| --- | --- | --- |
| macOS | macOS 11 or later on Apple silicon or Intel | Open the disk image and copy Winc to Applications. |
| Windows | Windows 10 1809 or later on x86_64 or ARM64 | Run the NSIS or MSI installer, or extract the portable ZIP. |
| Linux | x86_64 or ARM64 with glibc 2.28 or later and X11 or Wayland | Install the deb/rpm for your system, or make the AppImage executable and launch it. |

On Windows, these package-manager options are also available. Choose one installation method.

```powershell
winget install DEEIX-AI.Winc
```

```powershell
scoop bucket add extras
scoop install extras/winc
```

On x86_64 Arch Linux systems, install with `sudo pacman -S winc`. For the signed Winc repository,
which also serves Arch Linux ARM, see the [README](../README.md#platforms).

The Windows portable ZIP uses a `data` folder beside `winc.exe` for settings and state. Keep that
folder with the application when moving it. Without it, Winc uses your user profile.

Open **Settings → About → Check Now** to check for updates. Follow the message shown by your
installation: some packages update inside Winc, while others direct you to a download or package
manager. Update with `scoop update winc` on Scoop or `sudo pacman -Syu` on Arch. Read **Release Notes** to see
what changed. Save your work before restarting to apply an update.

## Your first five minutes

Open the command palette with **Show All Commands**. The default IntelliJ IDEA keymap uses
`Ctrl+Shift+A` on Windows/Linux and `⇧⌘A` on macOS. In the VS Code keymap, use `Ctrl+Shift+P` /
`⇧⌘P` or `F1`. Type part of a command name, select it, and press Enter. To run a named command in
this manual, find it in the palette.

1. Launch Winc. On the start page, choose the interface language, appearance, theme, and modules
   you want. These choices can be changed later in Settings.
2. Create a local folder named `Winc Notes` in your file manager. On the Winc start page, click
   **Open Folder** and select it. The file tree now shows that folder.
3. Click the `+` in the tab bar or run **New File**. Enter the text below.

   ```markdown
   # My first note

   Today I opened a folder in Winc.

   - Read the manual
   - Write a note
   ```

4. Run **Save**, name the file `notes.md`, and save it inside `Winc Notes`.
5. Run **Show Source and Preview** from the command palette. You can see the Markdown text and
   its formatted result together. If the preview pane is hidden, widen the window. Use **Show Source
   Only** to return to a single source pane.
6. Press `Ctrl+F` (`⌘F` on macOS), search for `note`, and step through the matches.
7. Change a sentence, save again, close the tab, and reopen `notes.md` from the file tree. The
   saved sentence should still be there.

## Find your way around

| Part of the window | What you use it for |
| --- | --- |
| File tree / sidebar | Browse folders, open files, and switch to project search. Right-click files or folders for available actions. |
| Tab bar | Switch documents. Use `+` to create a file and the close button to close a tab. |
| Editor | Edit source text, view a document, or compare changes. Split panes let you keep several views open. |
| Outline | Jump to headings, functions, and types in the current document. Its position is configurable. |
| Bottom or right panel | Work with terminals and other auxiliary views. Drag dividers to resize the space. |
| Status bar | Check cursor position, line endings, encoding, language, Git, and other document status. Click an item for its available choices. |
| Settings button | Open preferences, keyboard shortcuts, modules, and About. |

Some controls depend on the document type, current focus, and enabled modules. If a command is
missing or unavailable, first select the relevant document or panel and check **Settings → Modules**.

### Choose your keyboard layout

Winc provides IntelliJ IDEA, VS Code, and Eclipse keymaps. IntelliJ IDEA is the default. Open
**Settings → Shortcuts** to choose a keymap and look up the bindings actually active on your machine.
Custom shortcuts and Vim mode can change them.

| Action | IDEA: Windows/Linux | IDEA: macOS | VS Code: Windows/Linux | VS Code: macOS |
| --- | --- | --- | --- | --- |
| Show All Commands | Ctrl+Shift+A | ⇧⌘A | Ctrl+Shift+P / F1 | ⇧⌘P / F1 |
| Go to File | Ctrl+Shift+N | ⇧⌘O | Ctrl+P | ⌘P |
| Save | Ctrl+S | ⌘S | Ctrl+S | ⌘S |
| Find | Ctrl+F | ⌘F | Ctrl+F | ⌘F |
| Find in Files | Ctrl+Shift+F | ⇧⌘F | Ctrl+Shift+F | ⇧⌘F |
| Go to Line | Ctrl+G | ⌘L | Ctrl+G | ⌃G |
| Settings | Ctrl+Alt+S | ⌘, | Ctrl+, | ⌘, |
| Focus or Hide Terminal | Alt+F12 | ⌥F12 | `` Ctrl+` `` | `` ⌃` `` |

On macOS, `⌘` means Command, `⌥` Option, `⌃` Control, and `⇧` Shift. A shortcut such as
`Ctrl+K Ctrl+S` means two successive key combinations, not four keys held together. Markdown,
the terminal, search fields, and the file tree can assign different meanings to the same keys.
Check the scope in Shortcuts.

## Files, folders, and projects

### Open and organize files

Use **Open…** for a file and **Open Folder…** for a folder. **Go to File…** searches the current
project by file name. **Open Recent…** and **Open Recent File…** return to earlier work.

In the file tree, use the context menu to create, rename, copy, or delete items. Check the target
path in a dialog before confirming. A folder in the tree represents files on disk: renaming or
deleting there changes those files, not just the view.

If **Preview Tabs** is enabled, a single click opens a temporary preview tab. Opening another
file can reuse it. Double-click the file or edit its content to keep the tab. If you have enabled
double-click-to-close for tabs, use the file-tree double click or edit instead of double-clicking
the tab itself.

### Keep several folders or documents together

1. Open the first folder.
2. Run **Add Folder to Project…** to add another folder to the same project.
3. Run **Save Project As…** to save the folder collection as a `.winc-project` file.
4. Use **Open Project…** to return to it later. Keep the referenced folders available at their original paths.

When opening another folder, Winc may ask whether to use the current window or a new one. The
choice can be remembered in Settings. Dragging a folder into a window follows the configured
folder-drop behavior.

Run **Split Right** or **Split Down** to add a view, or **Move to New Split Right/Below** to move
the active tab. Click the pane you want to edit. Use **Next Split**, **Previous Split**, and
**Join All Splits** to navigate and return to one editor area.

## Save and recover your work

**Save** writes the current file to disk. **Save As…** chooses a different path. **Save All** saves
open documents that need saving. An untitled document needs a file name before it becomes a normal
file on disk.

In **Settings → General → Saving and Quitting**, set when Winc saves and what it does on exit.
Go to **Settings → General → Launch** to find **Restore Last Window**.

| Preference | Effect |
| --- | --- |
| Auto Save: Off | Save explicitly. This is the default. |
| Auto Save: On Focus Change | Save when switching tabs, the terminal, or applications. |
| Auto Save: 1 Second After Typing | Save after a pause in typing. |
| Hot Exit | Restore unsaved edits on the next launch instead of asking to save each one when quitting. Enabled by default. |
| Restore Last Window | Reopen the last folder/files and tabs when launching without an explicit target. Enabled by default. |

Hot Exit stores recoverable edits separately from the original file. Use **Save**
before opening the file in another program, running a tool that reads disk, or sharing it. Keep
regular backups or version control for important files.

If Winc restores an unsaved document, inspect it and save it to the intended path. If another
program changed a file, read Winc's reload/conflict notice before choosing a version.
Use **Reload All from Disk** to reread the files on disk. To recover unsaved edits, check
session recovery first.

If edits are missing after reopening, check the last project or standalone file window you used.
Before troubleshooting recovery files, close Winc and copy its state directory, including
`state.json` and the `backups` folder if present.

| Installation | State directory |
| --- | --- |
| Windows | `%LOCALAPPDATA%\winc` |
| Windows portable with `data` | `data` beside `winc.exe` |
| macOS | `~/Library/Application Support/winc` |
| Linux | `$XDG_STATE_HOME/winc` or `~/.local/state/winc` when the variable is unset |

## Edit and navigate text

### Everyday editing

Select text with the mouse or Shift plus movement keys. Use the usual Cut, Copy, Paste, Undo,
and Redo commands. The command palette also offers line comments, line movement, duplication,
sorting, case conversion, indentation, and whitespace cleanup.

Run **Toggle Word Wrap** to display a long line over several visual rows without changing the
file. Use the status-bar language selector if an untitled file or an unusual extension was
recognized as Plain Text. Check the encoding and line-ending choices before saving a file that
must match another tool's requirements.

If text looks garbled, use the status-bar encoding menu and choose **Reopen with Encoding**.
Reopening can discard unsaved edits, so keep a copy first. Once the text decodes correctly,
use **Save with Encoding** if you want to convert it, for example to UTF-8. If a tab is
read-only, check the lock icon or status notice for the cause before changing the file.

### Change repeated text with several cursors

1. Select a word or phrase in the editor.
2. Run **Add Selection to Next Match** repeatedly to include the occurrences you want. In IDEA,
   use `Alt+J` on Windows/Linux or `⌃G` on macOS. In VS Code, use `Ctrl+D` / `⌘D`.
3. Type the replacement once. It is inserted at every selected occurrence.
4. Run **Keep Only Primary Cursor** (normally Esc in the editor) to return to one cursor.

Use **Select All Occurrences** only when every matching occurrence should change. Undo reverses
the edit if the selected set was wrong.

### Navigate a longer file

- **Go to Line…** moves to a known line. **Go to Symbol in File…** and Outline find headings or
  code symbols.
- **Go to Definition** and **Find References** use the available navigation support. Winc has
  lightweight built-in navigation. A language server can provide richer results for supported languages.
- **Back** and **Forward** return through navigation locations.
- Use folding controls in the gutter to hide or reveal a section of text.

Large files may use reduced editing, highlighting, or language-service features. Follow the
read-only/status notice shown for that file. **Show Long Lines in Full** in the editor settings
controls whether lines over 10,000 characters are shown in full. The extra part appears without syntax highlighting.

### Vim mode

Run **Toggle Vim Mode**, or enable it in Settings. Press `i` to enter Insert mode and Esc to return
to Normal mode. Use **Save** or `:w` to save. Vim behavior also applies to supported previews and
lists, so check the focused area when a key behaves differently.

Settings includes Vim shortcut conflicts, relative line numbers, yank highlighting, and clipboard
behavior. If a familiar editor shortcut is intercepted, choose whether Vim or the editor owns it.
Winc implements Vim commands directly. Your Vim or Neovim plugins are unavailable in Winc.

## Find and replace

### In the current file

1. Run **Find**, enter the text, and use the next/previous controls to inspect matches.
2. Turn case sensitivity, whole-word matching, or regular expressions on only when needed.
3. Run **Replace** to show the replacement field.
4. Try **Replace This Match** first. Use **Replace All** after checking the scope and replacement.

If a literal search unexpectedly finds nothing, check whether the regular-expression toggle was
left on. When using regex replacement, verify the first result before applying it to every match.

### Across a project

Run **Find in Files** or **Replace in Files**. IDEA normally opens project search in a dialog.
Other keymaps normally use the sidebar. The location can be changed in Settings.

Open a result to inspect its surrounding text. Use the search controls to limit paths and choose
list/tree presentation. **Find in Folder…** in the file-tree menu is useful when only one subtree
should be searched. Project search follows ignore rules such as `.gitignore`. `files.exclude`
also affects the file tree, Go to File, and Find in Files.

Before replacing across files, check the file scope and matches, save or back up important work,
and review the resulting diff. Do not assume one Undo in one editor tab reverses every file.
If a remote search reports incomplete results, repeat it successfully before replacing all matches.

## Write Markdown and preview documents

### Work with source and preview

Save the document with its appropriate extension, such as `.md`. Use **Show Source Only**,
**Show Source and Preview**, or **Show Preview Only** for documents that offer these modes.
**Toggle Preview** alternates between source and preview. From split view it switches to preview
only. Winc remembers your chosen mode for files of the same type. In **Settings → Markdown**,
use **Split Preview Position** to choose where the preview appears. If the editor is too small to
show both panes, enlarge the window or choose a split position that fits.

For Markdown, you can work in the source or edit supported content in the preview. The command
palette includes headings, bold, italic, lists, links, images, code blocks, math, and tables.
The selection toolbar and block handles can also be enabled in **Settings → Markdown**.

Try this in a saved Markdown file. Create `next.md` beside it to try the relative link.

````markdown
## Project notes

Read the [next note](next.md).

- [ ] Review the draft
- [x] Create the folder

```rust
fn main() {
    println!("Hello");
}
```

$$
a^2 + b^2 = c^2
$$

```mermaid
flowchart LR
    Draft --> Review --> Publish
```
````

Relative links and local image paths are resolved relative to the document. Save the file before
setting up those links. If a link is in an editable preview, follow the modifier-click hint shown
when hovering over it. For pasted images, choose the destination folder and naming pattern in
Markdown settings, and keep those images with the document when sharing it.

Use **Markdown: Toggle Focus Mode** to emphasize the active paragraph, and
**Markdown: Toggle Typewriter Mode** to keep the current line centered. Remote image loading can
be disabled in Settings. Unavailable images may show their alternative text.

### Other document types

| Document | How to use it |
| --- | --- |
| Images and SVG | Open the file to inspect it. Zoom with Ctrl/⌘ plus the wheel, a pinch, or `+`, `-`, `0`. Drag or scroll to pan. Double-click fits the view. SVG source is available for editing. |
| CSV and TSV | Edit text or switch to a table preview. Column alignment in the text view changes display only. |
| XLSX | Read the workbook in the table view. It is not a spreadsheet editing/calculation application. |
| DOCX and EPUB | Read the converted document view. Use the originating application when you need to preserve and edit the original office/book layout. |
| PDF | View pages on macOS and Windows. This version does not provide PDF preview on Linux. |
| LaTeX | Edit source and use the available preview modes. Compiled PDF preview is available on macOS/Windows and needs a TeX tool. Inspect compilation status/errors when output is missing. |

Read the status notice when a preview looks incomplete. For example, SVG previews can report
omitted effects.

## Review and commit with Git

Install Git in the environment where the repository lives, enable the Git module, and open the
repository folder. If Winc cannot find local Git on PATH, set **Git Program** in **Settings → Git**.
Run **Git: Clone Repository…** to clone a repository or **Git: Initialize Repository** to put a
local folder under version control.

If Winc asks whether to trust a repository, review the listed hooks, credential helpers, or
other programs it can run before allowing them.

### Review and commit a small change

1. Edit and save a file.
2. Run **Git: Commit…** to open the changes list and commit view. Select a file to inspect its
   diff, or use **Git: Show Uncommitted Changes** to review files together. **Git: Show Changes**
   opens the diff for the current file.
3. Check the intended files or lines for the commit. If **Staging Area Layout** is enabled in Git
   settings, review the staged/unstaged groups and stage the intended changes instead.
4. Read the actual diff. Expand folded unchanged regions when context matters. Choose side-by-side
   or inline presentation to suit the window width.
5. Enter a commit message describing the change and commit. Confirm the success notice or log.
6. Use **Git: Push** when you are ready to send local commits to the remote. Review the target
   repository, branch, and outgoing commits if the confirmation view is enabled.

A commit records a local revision. Pushing sends commits to another repository. If a push fails,
inspect **Git: Show Output** before retrying. Authentication or network failures do not imply the
local commit was lost.

Use **Git: Fetch** to obtain remote information, **Git: Pull** to bring remote changes into the
current branch, and **Git: Switch Branch…** to change branches. Check the current branch and
uncommitted work first. **Git: Show Log**, **Git: Show History of Current File**, and **Git: Blame**
help explain earlier changes.

Rollback/discard commands remove selected uncommitted edits. Read the confirmation and diff before
discarding edits. Unstaging keeps the edits in your working files. When a merge reports conflicts, inspect both sides,
edit and save the intended result, and complete the merge through Git once the conflicts are resolved.

For multi-repository projects, verify the repository selected in the Git view. A command's target
is not necessarily every folder visible in the file tree.

### Optional AI commit messages

In **Settings → AI**, configure the service URL, API protocol, model, and required credentials,
then enable **Generate Commit Messages**. Select the changes and run **Git: Generate Commit Message**.
Read and edit the generated text before committing.

The selected changes, current branch name, and recent commit subjects are sent to the configured
model service. Use a service permitted for that code. The API key is stored in the local
configuration file. Redact it from screenshots, configuration examples, and issue reports.

## Use the terminal and run configurations

Enable the Terminal module, then run **Focus or Hide Terminal** or **New Terminal**. The shell
starts for the current context. Confirm its working directory before running commands.

Use **Split Terminal** to divide a terminal tab. Terminal commands also let you rename tabs,
move them to a group, move between the bottom/right panels, or place a terminal in the editor area.
**Terminal: Find** searches output. Closing a terminal ends its shell. Restored output shows earlier text.

On Windows, `Ctrl+C` copies when terminal text is selected. Without a selection it can interrupt
the running program. `Ctrl+Shift+C` / `Ctrl+Shift+V` provide explicit copy/paste on Windows/Linux.
On macOS use `⌘C` / `⌘V`. If a shell shortcut is intercepted, check Terminal settings and shortcut
scope rather than assuming editor bindings apply inside the terminal.

### Save a repeatable command

Open a local or WSL project folder. Run **Edit Run Configurations** to open or create
`.winc/run.json`, then enter and save this example.

```json
{
  "configurations": [
    {
      "name": "Greeting",
      "command": "echo Hello from Winc",
      "args": [],
      "cwd": ".",
      "env": {}
    }
  ]
}
```

Choose **Greeting** from **Select Run Configuration** in the run controls, then use
**Run Current Configuration**. The terminal
should print `Hello from Winc`. Replace the example with your project's actual command when ready.
Set `cwd` relative to the opened folder. List each argument separately in `args` and put extra
environment variables in `env`. Commands execute in the selected shell, so use syntax that shell understands.

Winc can detect common project commands when no run file exists. It asks for approval before
running configured commands as needed, and asks again if their command/arguments/directory/environment
change. Review that content before approving. Run configurations are unavailable for SSH projects.
Use the remote terminal there.

To run a saved script directly, open it inside a local project, enable the Terminal module, and
use **Run Current File**. On Windows, Winc recognizes `.py`, `.ps1`, `.cmd`, and `.bat`. On macOS
and Linux, it recognizes `.py`, `.sh`, `.bash`, `.zsh`, `.fish`, and executable scripts with a
shebang (`#!`). Install the required interpreter. For Python, use **Select Python Interpreter**
if Winc picks the wrong environment. For scripts inside a WSL distribution, use a run
configuration or run the script in the WSL terminal.

## Work over SSH or in WSL

### SSH folders

1. Enable **SSH Remote** in Modules.
2. Run **Remote: Connect to SSH Host…**.
3. Select a configured host or enter `user@host`. Configure the port and key if needed. Hosts can
   also be defined in `~/.ssh/config`.
4. Confirm that authentication and server preparation complete, then select the remote folder.
5. Check the host shown in the status bar before editing, saving, or opening a terminal.

The files and commands belong to that remote host. Winc prepares a server process there for remote
operations. If the server fails to install or start, Winc may fail to open the folder even when
plain SSH works.
Keep the reported error and check the host platform, connectivity, authentication, and permissions.

Remote search, Git, formatting, and terminals use the remote environment. A tool installed only on
your local computer does not make it available on the host. If the status shows disconnected or
not responding, reconnect and verify the file's saved state before assuming an edit reached disk.
Use **Remote: Disconnect** when finished.

### WSL on Windows

Install the desired WSL distribution first. Click the project name at the top of the file tree
and choose **Open WSL Folder → your distribution**, then select a directory. In the integrated
terminal, run `pwd` to confirm the Linux working directory. Use the tools installed inside the
distribution and check its Git configuration separately from Windows.

## Format code and use language servers

### Format a document

1. Open a supported source file and check its language in the status bar.
2. Open **Settings → Formatting**. Choose a formatter for that language or use the detected one.
3. If it is marked **Not installed**, install the external tool using its own instructions, or
   specify the correct executable through a custom command.
4. Run **Format Document**. Inspect the result, then save. Use **Format Selection** where supported.

Winc can use tools such as rustfmt, Prettier, Black, Ruff, and gofmt. Install the tools you choose if they are missing. **Format on Save** and fixing on save are separate choices. If a tool reads the file
on disk rather than the unsaved buffer, Winc reports that limitation. Inspect the save notice if
formatting fails: a successful save and a successful formatting operation are different outcomes.

For a project-provided formatter or command, check the approval prompt before running it. On
macOS, an application launched from the desktop may have a different environment from your shell. An absolute executable path, or launching with `winc --new-instance`, can help diagnose missing tools.

### Enable richer code assistance

Enable the Language Servers module and open **Settings → Language Servers**. Install the server
for your language in the environment that holds the project and configure its command if
necessary. Open a saved source file, use **Start Language Server**, and approve it for a project
you trust.

The language-server status item shows startup, problems, or failure. Its menu offers **Show Server
Log** and **Show Problems**. When supported by the server, use completion, hover, go to definition,
references, rename, and code actions. **Restart Language Server** is useful after changing its
configuration. Features depend on the server and document. Large files may be excluded.

Put server commands and settings in the user configuration. After installing `rust-analyzer`,
merge in the example below if you need to set Clippy as the check command.

```json
{
  "lsp": {
    "enabled": true,
    "commands": {
      "rust": "rust-analyzer"
    },
    "servers": {
      "rust-analyzer": {
        "settings": {
          "rust-analyzer": {
            "check": { "command": "clippy" }
          }
        }
      }
    }
  }
}
```

Install Rust, rust-analyzer, and Clippy before using this example. Use the setting names supported
by your server version.

## Personalize Winc

Use the Settings search box to find appearance, fonts, theme, language, editor behavior, previews,
Git, terminal, and modules. Set editor font size separately from whole-window zoom. You can select
light/dark themes, follow the system appearance, and import supported VS Code color themes.

### Shortcuts

Open **Keyboard Shortcuts**, select the keymap, and search for the command. Record or edit a binding,
check its scope and any conflict, then try it in the intended area. Importing another editor's
bindings does not add commands Winc does not implement.

For file-based configuration, this example selects VS Code keys and assigns F6 to Go to File.

```json
{
  "keyboard": {
    "keymap": "vscode",
    "shortcuts": {
      "quickOpen": ["f6"]
    }
  }
}
```

### Settings files and portability

Prefer the Settings interface for ordinary changes. If editing JSON directly, merge the needed
keys into the existing object rather than replacing unrelated settings.

| Location | Purpose |
| --- | --- |
| Windows: `%APPDATA%\winc\config.json` | User settings. |
| macOS: `~/Library/Application Support/winc/config.json` | User settings. |
| Linux: `$XDG_CONFIG_HOME/winc/config.json`, normally `~/.config/winc/config.json` | User settings. |
| Windows portable: `data/config.json` beside `winc.exe` | Portable user settings. |
| Project: `.winc/config.json` | Overrides for the supported `format` and `files` sections in a local or WSL project. |
| Project: `.winc/run.json` | Run configurations for a local or WSL project. |

The project configuration is not a second full user configuration: themes, shortcuts, and language
server settings do not belong there. For example, this local project file excludes generated output
and turns on formatting before save.

```json
{
  "files": {
    "exclude": ["generated/"]
  },
  "format": {
    "onSave": true
  }
}
```

Exclusions hide matching paths from relevant project views and searches. Formatting still needs
an available formatter and any required approval. Winc reads project settings for local and WSL
folders. SSH folders use your user settings.

Use **Export Settings…** and **Import Settings…** to move preferences between machines. Import
replaces settings and backs up the previous configuration. Review the import/export prompts and
the file before sharing it, especially if your setup contains service credentials or headers.
Themes may also need their files in the user `themes` directory. `state.json` is application-managed
session state, not a file to edit for ordinary preferences.

## Use the command line

Install the `winc` command first. Windows installers and the supported Linux packages provide it
on PATH. For the portable ZIP, add its folder to PATH if you want to run `winc` by name. On macOS, choose **Winc → Install winc Command…**, or run
**Shell Command: Install winc Command**. For AppImage, use that command in the palette.

| Command | Result |
| --- | --- |
| `winc .` | Open the current folder. |
| `winc -a .` | Add the current local folder to the current window's project. |
| `winc notes.md` | Open a file. Quote paths containing spaces. |
| `winc file.rs:12:5` | Open at line 12, column 5. Positions start at 1. |
| `winc --diff old.txt new.txt` | Compare two files. |
| `winc --wait notes.md` | Keep the calling command waiting until the specified tab closes. |
| `winc --new-instance .` | Open an independent instance rather than forwarding to an existing one. |
| `winc ssh://user@host/home/user/project` | Open a folder on an SSH host. |
| `winc --wsl Ubuntu /home/me/project` | On Windows, open a folder in the named WSL distribution. |
| `winc --version` | Print the installed version. |
| `winc --help` | Show the options supported by this installation. |

Read text from a pipeline with `winc -`. For example, `git log --oneline | winc -` opens the output
as text. Standard-input and `--wait` sessions are temporary. Winc keeps your saved workspace session for regular launches.

To use Winc as the editor for the current Git repository, run this inside that repository.

```text
git config core.editor "winc --wait"
```

When Git opens a message, edit and save it, then close its tab so Git can continue. Saving alone
does not end the wait. This command changes the current repository's Git editor setting.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| A shortcut does something unexpected | Check IDEA/VS Code/Eclipse selection, custom bindings, Vim conflicts, and focused area in Shortcuts. Use the command palette to confirm the action. |
| A file disappears when another opens | It may be a temporary preview tab. Double-click the file in the tree or edit it to keep it. |
| Another program shows the old contents | Check the full path and whether Winc is editing a local or remote copy. Save the document explicitly. |
| A text file shows garbled characters or opens read-only | Check the lock or status notice. If the encoding was misidentified, keep a copy of any edits and use Reopen with Encoding. |
| Search cannot find a file | Check the opened folders, path filters, `.gitignore`, and `files.exclude`. Confirm that remote results are complete. |
| A Markdown image is missing | Check the path relative to the saved document, the actual image file, remote image preference, and connection. |
| PDF preview is unavailable | This version supports it on macOS/Windows. On Linux, use an external reader. Also check whether the PDF is encrypted, damaged, or unsupported. |
| Formatting says a tool is missing | Check the selected formatter, installed executable, PATH/custom command, document language, and local versus remote environment. |
| Language assistance is absent | Check the module, installed server, project approval, server status/log, document size, and whether another window owns the service. |
| Git commands fail | Check that Git is installed where the repository lives. Verify the repository, branch, and credentials, then open Git: Show Output. |
| The terminal has the wrong tools | Check its shell, working directory, environment, SSH host, or WSL distribution. Open a new terminal after changing shell settings. |
| SSH connects but Winc cannot open the folder | Read the server preparation error and check host support and permission to install/run the Winc server. |
| A JSON settings edit is ignored | Check valid JSON/JSONC, key spelling, value type, and user versus project scope. Read **Recent Notices** and inspect `config.json.bak` if a settings write reports a backup. |
| `winc` is not found in a shell | Install the command as described above, check PATH, and reopen the shell. Portable ZIP users need to configure access to the executable themselves. |
| A long line or file has reduced features | Read its status notice and the Show Long Lines in Full setting. Reduced features can be intentional for large documents. |
| An update fails | Check About for the exact error, network/proxy, package-manager update method, and installation write permissions. Use the official download if your build directs you there. |

For a broader problem, run **Recent Notices** and keep the relevant error text. Avoid deleting all
settings or state as a first troubleshooting step: it can remove the information or recovery data
needed to understand the problem.

## Get help

Search [existing issues](https://github.com/DEEIX-AI/Winc/issues) before reporting a bug. For a new
issue, fill in the appropriate [issue form](https://github.com/DEEIX-AI/Winc/issues/new/choose) with
the details below.

- Version/system information copied from **Settings → About**.
- Installation package, operating system, and the selected keymap where relevant.
- The smallest steps and sample file that reproduce it, expected behavior, and actual behavior.
- The relevant notice, Git/server output, or screenshot, with secrets and private file content removed.
- For remote work, the host system or WSL distribution and whether the problem also occurs locally.

For usage discussions and contact options, see [Contact](../README.md#contact). Report security
vulnerabilities through the private route in [SECURITY.md](../.github/SECURITY.md).
