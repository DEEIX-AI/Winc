//! 插件语言的编辑元数据。

/// 一种没有高亮规则的插件语言声明。
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct LanguageDefinition {
    /// 语言标识。
    pub id: String,
    /// 显示名称。
    pub name: String,
    /// 可识别的扩展名。
    pub extensions: Vec<String>,
    /// 可识别的完整文件名。
    pub file_names: Vec<String>,
    /// 行注释符。
    pub line_comments: Vec<String>,
    /// 块注释的开头和结尾。
    pub block_comments: Vec<(String, String)>,
    /// 块注释是否可以嵌套。
    pub nested_comments: bool,
    /// 一级缩进。
    pub indent_unit: Option<String>,
    /// 增加缩进的行末字符。
    pub indent_after: Vec<char>,
    /// 单引号是否界定字符串。
    pub single_quotes: bool,
    /// 反引号是否界定字符串。
    pub backticks: bool,
    /// 是否支持三引号字符串。
    pub triple_quotes: bool,
    /// 包围选区的额外字符。
    pub surround: Vec<char>,
    /// 名字中间允许的额外字符。
    pub name_chars: Vec<char>,
}
