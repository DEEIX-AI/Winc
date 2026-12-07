## 读取配置文件时发现的问题。

config-read-failed = 无法读取配置文件（{ $error }），已使用默认设置
config-invalid-json = 配置文件不是有效的 JSON，已使用默认设置
config-root-not-object = 配置文件的顶层应为对象，已使用默认设置
config-unknown-key = 无法识别 { $key }，已忽略
config-project-read-failed = 无法读取（{ $error }），已忽略
config-project-invalid-json = 不是有效的 JSON 对象，已忽略
config-project-unsupported-key = 项目设置仅支持 format 和 files，已忽略 { $key }

## 用户主题（themes/*.json）。

config-custom-theme-invalid-json = 主题文件不是有效的 JSON，已忽略
config-custom-theme-read-failed = 无法读取（{ $error }），已忽略
config-custom-theme-invalid-id = 文件名不是有效的 UTF-8，已忽略
config-custom-theme-built-in-id = 文件名与内置主题的 id 相同，已忽略
config-custom-theme-root-not-object = 主题文件的顶层应为对象，已忽略
config-custom-theme-unknown-base = base 中的内置主题「{ $value }」不存在，已忽略
config-custom-theme-invalid-color = { $name } 应为 #RRGGBB 或 #RGB 格式的颜色，已忽略

## 运行配置（.winc/run.json）。

config-run-read-failed = 无法读取（{ $error }），已忽略
config-run-invalid-json = 文件格式无效，应为包含 configurations 数组的 JSON 对象，已忽略
config-run-unsupported-key = 不支持字段 { $key }，已忽略
config-run-invalid-entry = 第 { $index } 项无效，已忽略：name 和 command 必须是非空字符串，args 必须是字符串数组，env 必须是值为字符串的对象
config-run-duplicate-name = 配置名「{ $name }」重复，已忽略后一项
config-run-template-note = 每项需要 name 和 command；args、cwd、env 为可选项。

## 各项设置的值不符合要求时。

config-theme-invalid = { $name } 的值只能是 auto、dark 或 light，已忽略
config-render-whitespace-invalid = { $name } 的值只能是 none、boundary、selection、leading、trailing 或 all，已忽略
config-bracket-guides-invalid = { $name } 的值只能是 false、true 或 "active"，已忽略
config-cursor-style-invalid = { $name } 的值只能是 line、block 或 underline，已忽略
config-right-click-invalid = { $name } 的值只能是 menu 或 copyOrPaste，已忽略
config-smooth-caret-invalid = { $name } 的值只能是 off、snappy 或 gliding，已忽略
config-open-worktree-invalid = { $name } 的值只能是 ask、newWindow 或 currentWindow，已忽略
config-pull-invalid = { $name } 的值只能是 config、merge 或 rebase，已忽略
config-forge-invalid = { $name } 的值只能是 github、gitlab、bitbucket、gitea 或 forgejo，已忽略
config-proxy-invalid = { $name } 不是有效的代理地址，未使用
config-ai-protocol-invalid = { $name } 的值只能是 chatCompletions、responses、messages 或 interactions，已忽略
config-ai-header-invalid = { $name } 不是有效的请求头，已忽略
config-log-placement-invalid = { $name } 的值只能是 panel 或 editor，已忽略
config-auto-save-invalid = { $name } 的值只能是 off、onFocusChange 或 afterDelay，已忽略
config-drop-folder-invalid = { $name } 的值只能是 ask、add 或 open，已忽略
config-startup-view-invalid = { $name } 的值只能是 startPage、newFile 或 terminal，已忽略
config-find-in-files-invalid = { $name } 的值只能是 sidebar 或 dialog，已忽略
config-tree-sort-order-invalid = { $name } 的值只能是 name 或 modified，已忽略
config-keymap-invalid = { $name } 的值只能是 idea、vscode 或 eclipse，已忽略
config-shortcuts-invalid = { $name } 应为对象，各项的值为按键写法的数组，已忽略
config-shortcut-unknown-command = keyboard.shortcuts 中的命令「{ $name }」不存在，已忽略
config-shortcut-invalid-key = keyboard.shortcuts.{ $name } 中的「{ $key }」不是有效的按键写法，已忽略
config-shortcut-invalid-target = keyboard.shortcuts 中的命令名「{ $name }」写法不对，已忽略
config-vim-clipboard-invalid = { $name } 的值只能是 register、yank 或 always，已忽略
config-vim-handle-keys-invalid = { $name } 应为对象，各项的值只能是 vim 或 app，已忽略
config-vim-leader-invalid = { $name } 应为一个按键的记法，已忽略
config-vim-keys-invalid = { $name } 应为映射的数组，各项含 mode（normal、visual、insert 或 operator）、keys 与 to，已忽略
config-background-fit-invalid = { $name } 的值只能是 fill、fit、stretch 或 tile，已忽略
config-text-width-invalid = { $name } 的值只能是 standard、wide 或 full，已忽略
config-split-preview-position-invalid = { $name } 的值只能是 right、left、bottom 或 top，已忽略
config-outline-position-invalid = { $name } 的值只能是 sidebar、bottom 或 right，已忽略
config-language-invalid = { $name } 的值只能是 auto、zh-CN 或 en-US，已忽略
config-not-integer = { $name } 应为整数（当前为 { $value }），已忽略
config-not-string = { $name } 应为字符串，已忽略
config-not-string-or-array = { $name } 应为字符串或字符串数组，已忽略
config-terminal-position-invalid = { $name } 应为 "bottom" 或 "right"，已忽略
config-title-bar-style-invalid = { $name } 应为 "custom" 或 "native"，已忽略
config-option-as-meta-invalid = { $name } 应为 "left"、"right"、"both" 或 "none"，已忽略
config-not-array = { $name } 应为数组，已忽略
config-item-not-non-empty-string = { $name } 中的项应为非空字符串，已忽略
config-item-not-column = { $name } 中的项应为 1 至 { $max } 的整数，已忽略
config-item-not-string = { $name } 中的项应为字符串，已忽略
config-not-object = { $name } 应为对象，已忽略
config-not-string-map = { $name } 应为值为字符串的对象，已忽略
config-remote-folder-invalid = { $name }：键应写成「主机:/远端目录」，如 devbox:/home/me，已忽略
config-remote-folder-duplicate = { $name }：与前面的一项是同一个远端目录，已忽略
config-duplicate-language = { $name } 中「{ $language }」与另一项指向同一种语言，已使用「{ $language }」
config-unknown-language = { $name } 中有无法识别的语言「{ $language }」，已忽略
config-invalid-extension = { $name } 中的「{ $extension }」不是扩展名，已忽略
config-empty = { $name } 为空，已忽略
config-not-bool = { $name } 应为 true 或 false，已忽略
config-not-number = { $name } 应为数字，已忽略
config-out-of-range = { $setting } 超出{ $label }范围（{ $range }），已忽略
config-label-font-size = 字号
config-label-line-height = 行高
config-label-font-weight = 字重
config-label-background-opacity = 背景透明度
config-label-zoom = 界面缩放
config-label-tab-width = 制表符长度
config-label-vim-scroll-off = 光标与窗口边缘之间保留的行数
config-label-vim-timeout-len = 映射等待后续按键的毫秒数
config-label-vim-yank-highlight = 复制后高亮的毫秒数
config-label-repository-scan-depth = 仓库扫描深度
config-label-ai-timeout = 等待模型响应的秒数
config-label-lines = 行数
config-label-contrast = 对比度

config-plugin-invalid = 插件字段无效：{ $field }
config-plugin-syntax = plugin.json 不是有效的 JSONC，第 { $line } 行第 { $column } 列：{ $reason }
config-plugin-unknown-permission = 未知的插件权限：{ $permission }
config-plugin-invalid-entry = { $field } 的第 { $index } 项无效
config-plugin-invalid-command-field = 第 { $index } 个命令条目的 { $field } 字段无效
config-plugin-secret-reference = 机密值只能在命令的 env 中引用，{ $field } 中的引用无效：{ $command }
config-plugin-when-setting = { $field } 中的 when 条件引用了不存在的设置或机密设置，取值类型不符，或 gitHosts 引用的不是字符串设置：{ $entry }

config-plugin-unknown-setting = { $field }：未知设置 { $key }
config-plugin-unknown-input = { $field }：未知输入 { $key }
config-plugin-input-limit = { $field }：第 { $index } 项超过 { $limit } 个输入的上限
config-plugin-input-candidate-count = { $field }：第 { $index } 项的 default 须列出 1 至 { $limit } 个候选路径
config-plugin-input-candidate-path = { $field }：第 { $index } 项的 default 含有无效的候选路径 { $path }。候选路径须相对于项目目录，以 / 分隔，至多 { $limit } 段，不能含有变量，不能以 ~ 开头，也不能含有空段、. 段或 .. 段
config-plugin-dialog-limit = { $field }：第 { $index } 项超过 { $limit } 个对话框的上限
config-plugin-dialog-field-limit = { $field }：第 { $index } 项超过 { $limit } 个字段的上限
config-plugin-dialog-button-limit = { $field }：第 { $index } 项超过 { $limit } 个底部按钮的上限
config-plugin-unknown-variable = { $field }：未知变量 { $name }
config-plugin-uncovered-command = { $field }：权限未覆盖 { $command }
config-plugin-confirm-run-on-save = { $field }：{ $command } 设置了 confirm，已忽略其 runOnSave
config-plugin-confirm-limit = { $field }：{ $command } 的 confirm 文字超过 { $limit } 个字符
config-plugin-locale-invalid = 无效的语言文件：{ $file }
config-plugin-locale-size = 语言文件 { $file } 超过 { $limit } 字节
config-plugin-locale-missing-key = 缺少语言键：{ $key }
config-plugin-locale-blank = { $key } 的译文为空白，已改为显示引用
config-plugin-locale-too-long = { $key } 的译文超过 { $limit } 个字符，已改为显示引用

config-json-expected-value = 此处应为一个值
config-json-expected-key = 此处应为带引号的键
config-json-expected-colon = 键之后应为冒号
config-json-expected-comma-brace = 此处应为逗号或右花括号
config-json-expected-comma-bracket = 此处应为逗号或右方括号
config-json-unclosed-string = 字符串没有结束引号
config-json-bad-escape = 字符串中的转义无效
config-json-bad-number = 数字无效
config-json-unclosed-comment = 块注释没有结束
config-json-trailing = 文档结束后还有多余的内容
config-json-too-deep = 嵌套层数过多
