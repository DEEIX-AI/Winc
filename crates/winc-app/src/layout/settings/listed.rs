//! 设置页中随状态列出的行。

use super::*;

/// 设置页中随状态列出的行：格式化页的各语言，Vim 分组下与快捷键冲突的键。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listed {
    /// 「格式化工具」一组列出的语言 id。
    pub format: Vec<&'static str>,
    /// Some 表示有待导入的主题，值表示已有同名用户主题。
    pub theme_import: Option<bool>,
    /// 「修复工具」一组列出的语言 id。
    pub fix: Vec<&'static str>,
    /// 「服务器」一组列出的各行：（语言 id，该语言的第几个服务器）。语言包括配置了命令的、内置
    /// 服务器已安装的，以及在设置中加入的。
    pub lsp: Vec<(&'static str, usize)>,
    /// 已安装的插件行数。
    pub plugins: usize,
    /// 各插件行的说明。
    pub plugin_details: Vec<String>,
    pub(crate) plugin_values: Vec<Vec<PluginValueRow>>,
    pub(crate) plugin_inputs: Vec<PluginInputsListed>,
    pub(crate) plugin_page: Option<usize>,
    pub(crate) plugin_details_page: Vec<PluginPageRow>,
    pub(crate) plugin_project: Option<String>,
    pub(crate) plugin_detail_text: Vec<String>,
    /// 各插件设置页「提供」一组列出的贡献。
    pub(crate) plugin_provides: Vec<Vec<ProvidesLine>>,
    /// 各插件设置页「后台命令」一组的内容。
    pub(crate) plugin_runs: Vec<PluginRunsListed>,
    /// 打开着的插件设置页「按钮与命令」一组的各行。
    pub(crate) plugin_shown: Vec<PluginShownLine>,
    pub(crate) plugin_filter: String,
    pub(crate) installed_matches: Vec<usize>,
    /// 已安装插件行的显示顺序：开启的插件在前，其余在后，各组内保持插件目录中的顺序。
    pub(crate) installed_order: Vec<usize>,
    pub(crate) community_matches: Vec<usize>,
    pub(crate) community: CommunityView,
    /// 各插件设置页中「快捷键」一组列出的行。
    pub(crate) plugin_keys: Vec<PluginKeysListed>,
    /// 插件设置页「需要的程序」一组列出的行，在后台查找后更新查找结果。
    pub(crate) plugin_required: Option<RequiredListed>,
    /// 「快捷键冲突」一组列出的键：与 `Ctrl` 组合、Vim 有命令、编辑区也有快捷键的字符。Vim
    /// 模式关闭时为空，不列出这一组。
    pub vim_keys: Vec<char>,
    /// 「请求头」一组列出的请求头名称，即 `ai.headers` 中的各项，按名称排列。
    pub ai_headers: Vec<&'static str>,
    /// 插件为某些语言开启了保存时格式化时「保存时格式化」一行的说明。
    pub(crate) format_on_save_note: Option<String>,
}

impl Listed {
    /// 返回设置项 `setting` 的说明。「保存时格式化」有随插件变化的说明时用它。
    pub(crate) fn description(&self, setting: Setting) -> Option<Cow<'_, str>> {
        match (setting, &self.format_on_save_note) {
            (Setting::FormatOnSave, Some(note)) => Some(Cow::Borrowed(note)),
            _ => setting.description(),
        }
    }
}
