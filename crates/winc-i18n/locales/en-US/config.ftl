## Problems found while reading the configuration file.

config-read-failed = Couldn’t read the configuration file ({ $error }); using default settings
config-invalid-json = The configuration file isn’t valid JSON; using default settings
config-root-not-object = The top level of the configuration file should be an object; using default settings
config-unknown-key = Unknown setting { $key }; ignored
config-project-read-failed = Couldn’t read ({ $error }); ignored
config-project-invalid-json = Not a valid JSON object; ignored
config-project-unsupported-key = Project settings support only format and files; ignored { $key }

## 用户主题（themes/*.json）。

config-custom-theme-invalid-json = The theme file isn’t valid JSON; ignored
config-custom-theme-read-failed = Couldn’t read ({ $error }); ignored
config-custom-theme-invalid-id = The file name isn’t valid UTF-8; ignored
config-custom-theme-built-in-id = The file name is the ID of a built-in theme; ignored
config-custom-theme-root-not-object = The top level of the theme file should be an object; ignored
config-custom-theme-unknown-base = No built-in theme “{ $value }” for base; ignored
config-custom-theme-invalid-color = { $name } should be a #RRGGBB or #RGB color; ignored

## 运行配置（.winc/run.json）。

config-run-read-failed = Couldn’t read ({ $error }); ignored
config-run-invalid-json = Invalid file format: expected a JSON object with a configurations array; ignored
config-run-unsupported-key = Unsupported field { $key }; ignored
config-run-invalid-entry = Entry { $index } is invalid and was ignored: name and command must be non-empty strings, args an array of strings, and env an object of strings
config-run-duplicate-name = Duplicate configuration name “{ $name }”; later entries were ignored
config-run-template-note = Each entry requires name and command; args, cwd, and env are optional.

## Problems with setting values.

config-theme-invalid = { $name } must be auto, dark, or light; ignored
config-render-whitespace-invalid = { $name } must be none, boundary, selection, leading, trailing, or all; ignored
config-bracket-guides-invalid = { $name } must be false, true, or "active"; ignored
config-cursor-style-invalid = { $name } must be line, block, or underline; ignored
config-right-click-invalid = { $name } must be menu or copyOrPaste; ignored
config-smooth-caret-invalid = { $name } must be off, snappy, or gliding; ignored
config-open-worktree-invalid = { $name } must be ask, newWindow, or currentWindow; ignored
config-pull-invalid = { $name } must be config, merge, or rebase; ignored
config-forge-invalid = { $name } can only be github, gitlab, bitbucket, gitea or forgejo; ignored
config-proxy-invalid = { $name } is not a valid proxy address; not used
config-ai-protocol-invalid = { $name } must be chatCompletions, responses, messages, or interactions; ignored
config-ai-header-invalid = { $name } is not a valid request header; ignored
config-log-placement-invalid = { $name } must be panel or editor; ignored
config-auto-save-invalid = { $name } must be off, onFocusChange, or afterDelay; ignored
config-drop-folder-invalid = { $name } must be ask, add, or open; ignored
config-startup-view-invalid = { $name } must be startPage, newFile, or terminal; ignored
config-find-in-files-invalid = { $name } must be sidebar or dialog; ignored
config-tree-sort-order-invalid = { $name } must be name or modified; ignored
config-keymap-invalid = { $name } must be idea, vscode or eclipse; ignored
config-shortcuts-invalid = { $name } should be an object whose values are arrays of keys; ignored
config-shortcut-unknown-command = Unknown command “{ $name }” in keyboard.shortcuts; ignored
config-shortcut-invalid-key = “{ $key }” in keyboard.shortcuts.{ $name } is not a valid key; ignored
config-shortcut-invalid-target = Invalid command name “{ $name }” in keyboard.shortcuts, ignored
config-vim-clipboard-invalid = { $name } must be register, yank, or always; ignored
config-vim-handle-keys-invalid = { $name } should be an object whose values are vim or app; ignored
config-vim-leader-invalid = { $name } should be the notation of one key; ignored
config-vim-keys-invalid = { $name } should be an array of mappings, each with mode (normal, visual, insert, or operator), keys, and to; ignored
config-background-fit-invalid = { $name } must be fill, fit, stretch, or tile; ignored
config-text-width-invalid = { $name } must be standard, wide, or full; ignored
config-split-preview-position-invalid = { $name } must be right, left, bottom or top and was ignored
config-outline-position-invalid = { $name } must be sidebar, bottom, or right and was ignored
config-language-invalid = { $name } must be auto, zh-CN, or en-US; ignored
config-not-integer = { $name } should be an integer (currently { $value }); ignored
config-not-string = { $name } should be a string; ignored
config-not-string-or-array = { $name } should be a string or an array of strings; ignored
config-terminal-position-invalid = { $name } should be "bottom" or "right"; ignored
config-title-bar-style-invalid = { $name } should be "custom" or "native"; ignored
config-option-as-meta-invalid = { $name } should be "left", "right", "both", or "none"; ignored
config-not-array = { $name } should be an array; ignored
config-item-not-non-empty-string = Items in { $name } should be non-empty strings; ignored
config-item-not-column = Items in { $name } should be whole numbers from 1 to { $max }; ignored
config-item-not-string = Items in { $name } should be strings; ignored
config-not-object = { $name } should be an object; ignored
config-not-string-map = { $name } should be an object of strings; ignored
config-remote-folder-invalid = { $name }: the key should be written as host:/remote/folder, such as devbox:/home/me; ignored
config-remote-folder-duplicate = { $name } names the same remote folder as an earlier entry; ignored
config-duplicate-language = “{ $language }” in { $name } refers to the same language as another entry; using “{ $language }”
config-unknown-language = Unknown language “{ $language }” in { $name }; ignored
config-invalid-extension = “{ $extension }” in { $name } is not a file extension; ignored
config-empty = { $name } is empty; ignored
config-not-bool = { $name } should be true or false; ignored
config-not-number = { $name } should be a number; ignored
config-out-of-range = { $setting } is outside the { $label } range ({ $range }); ignored
config-label-font-size = font size
config-label-line-height = line height
config-label-font-weight = font weight
config-label-background-opacity = background opacity
config-label-zoom = zoom
config-label-tab-width = tab width
config-label-vim-scroll-off = lines kept around the cursor
config-label-vim-timeout-len = milliseconds a mapping waits for more keys
config-label-vim-yank-highlight = milliseconds a yank stays highlighted
config-label-repository-scan-depth = repository scan depth
config-label-ai-timeout = model response timeout in seconds
config-label-lines = line count
config-label-contrast = contrast

config-plugin-invalid = Invalid plugin field: { $field }
config-plugin-syntax = plugin.json is not valid JSONC at line { $line }, column { $column }: { $reason }
config-plugin-unknown-permission = Unknown plugin permission: { $permission }
config-plugin-invalid-entry = Invalid entry { $index } in { $field }
config-plugin-invalid-command-field = Invalid { $field } in command entry { $index }
config-plugin-secret-reference = A secret can only be referenced in env, not in { $field }: { $command }
config-plugin-when-setting = The when condition in { $field } uses an unknown or secret setting, a value of the wrong type, or a gitHosts setting that is not a string setting: { $entry }

config-plugin-unknown-setting = { $field }: Unknown setting { $key }
config-plugin-unknown-input = { $field }: Unknown input { $key }
config-plugin-input-limit = { $field }: Entry { $index } exceeds the limit of { $limit } inputs
config-plugin-input-candidate-count = { $field }: Entry { $index } must list 1 to { $limit } candidate paths in default
config-plugin-input-candidate-path = { $field }: Invalid candidate path in default of entry { $index }: { $path }. Write a path relative to the project folder, with at most { $limit } segments separated by /. Variables, a leading ~ and empty, . or .. segments are not allowed
config-plugin-dialog-limit = { $field }: Entry { $index } exceeds the limit of { $limit } dialogs
config-plugin-dialog-field-limit = { $field }: Entry { $index } exceeds the limit of { $limit } fields
config-plugin-dialog-button-limit = { $field }: Entry { $index } exceeds the limit of { $limit } footer buttons
config-plugin-unknown-variable = { $field }: Unknown variable { $name }
config-plugin-uncovered-command = { $field }: Permission does not cover { $command }
config-plugin-confirm-run-on-save = { $field }: { $command } has confirm, so its runOnSave is ignored
config-plugin-confirm-limit = { $field }: The confirm text of { $command } exceeds { $limit } characters
config-plugin-locale-invalid = Invalid locale file: { $file }
config-plugin-locale-size = Locale file { $file } exceeds { $limit } bytes
config-plugin-locale-missing-key = Missing locale key: { $key }
config-plugin-locale-blank = The translation of { $key } is blank, so the reference is shown instead
config-plugin-locale-too-long = The translation of { $key } is longer than { $limit } characters, so the reference is shown instead

config-json-expected-value = expected a value
config-json-expected-key = expected a quoted key
config-json-expected-colon = expected a colon after the key
config-json-expected-comma-brace = expected a comma or a closing brace
config-json-expected-comma-bracket = expected a comma or a closing bracket
config-json-unclosed-string = the string has no closing quote
config-json-bad-escape = invalid escape sequence in a string
config-json-bad-number = invalid number
config-json-unclosed-comment = the block comment is not closed
config-json-trailing = unexpected content after the end of the document
config-json-too-deep = nesting is too deep
