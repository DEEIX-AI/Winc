//! 比 [`TokenKind`] 更细的着色类别。主题按这些名称指定颜色，未指定时按 [`TokenKind`] 着色。

use std::collections::HashMap;
use std::sync::{LazyLock, PoisonError, RwLock};

use crate::TokenKind;
use crate::definition::KINDS;

/// 记号的细分类别及其所在的语言。默认值没有细分类别，也不属于任何语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TokenScope {
    /// 词法细分类别或语义修饰符组合的编号，没有细分类别时为零。
    name: u8,
    language: LanguageKey,
}

/// 语言标识在进程内的编号，零表示没有语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct LanguageKey(u16);

impl LanguageKey {
    /// 返回标识 `id` 的编号，首次出现的标识取得新编号。编号用尽时返回默认值。
    pub fn of(id: &str) -> Self {
        static KEYS: LazyLock<RwLock<HashMap<String, u16>>> = LazyLock::new(RwLock::default);
        if let Some(&key) = KEYS.read().unwrap_or_else(PoisonError::into_inner).get(id) {
            return Self(key);
        }
        let mut keys = KEYS.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(&key) = keys.get(id) {
            return Self(key);
        }
        let Ok(next) = u16::try_from(keys.len() + 1) else {
            return Self::default();
        };
        keys.insert(id.to_owned(), next);
        Self(next)
    }
}

/// 细分类别：名称、所属的类别、未指定颜色时依次参照的上级名称（没有时为空）。
///
/// 名称沿用语言服务器的写法，点号之后是修饰符。
const SCOPES: &[(&str, TokenKind, &str)] = {
    use TokenKind as K;
    &[
        ("controlKeyword", K::Keyword, ""),
        ("modifier", K::Keyword, ""),
        ("selfParameter", K::Keyword, ""),
        ("clsParameter", K::Keyword, ""),
        ("class", K::Type, ""),
        ("interface", K::Type, ""),
        ("struct", K::Type, ""),
        ("enum", K::Type, ""),
        ("typeParameter", K::Type, ""),
        ("typeAlias", K::Type, ""),
        ("typedef", K::Type, ""),
        ("union", K::Type, ""),
        ("concept", K::Type, ""),
        ("delegate", K::Type, ""),
        ("recordClass", K::Type, "class"),
        ("recordStruct", K::Type, "struct"),
        ("type.defaultLibrary", K::Type, ""),
        ("class.defaultLibrary", K::Type, "class"),
        ("interface.defaultLibrary", K::Type, "interface"),
        ("struct.defaultLibrary", K::Type, "struct"),
        ("enum.defaultLibrary", K::Type, "enum"),
        ("builtinType", K::Builtin, ""),
        ("primitive", K::Builtin, ""),
        ("module", K::Namespace, ""),
        ("method", K::Function, ""),
        ("member", K::Function, "method"),
        ("extensionMethod", K::Function, "method"),
        ("function.declaration", K::Function, ""),
        ("method.declaration", K::Function, "method"),
        ("function.defaultLibrary", K::Function, ""),
        ("method.defaultLibrary", K::Function, "method"),
        ("field", K::Property, ""),
        ("event", K::Property, ""),
        ("property.readonly", K::Property, ""),
        ("variable.readonly", K::Variable, ""),
        ("variable.defaultLibrary", K::Variable, ""),
        ("templateParameter", K::Parameter, ""),
        ("macroParameter", K::Parameter, ""),
        ("comment.documentation", K::Comment, ""),
        ("xmlDocCommentText", K::Comment, "comment.documentation"),
        ("xmlDocCommentName", K::Comment, "comment.documentation"),
        (
            "xmlDocCommentDelimiter",
            K::Comment,
            "comment.documentation",
        ),
        (
            "xmlDocCommentAttributeName",
            K::Comment,
            "comment.documentation",
        ),
        ("excludedCode", K::Comment, ""),
        ("regexp", K::String, ""),
        ("character", K::String, ""),
        ("header", K::String, ""),
        ("formatSpecifier", K::String, ""),
        ("stringVerbatim", K::String, ""),
        ("string.symbol", K::String, ""),
        ("string.path", K::String, ""),
        ("string.placeholder", K::Escape, ""),
        ("operatorOverloaded", K::Operator, ""),
        ("directive", K::Decorator, ""),
        ("label", K::Tag, ""),
        ("punctuation", K::Text, ""),
    ]
};

/// 同一记号可同时命中的修饰符。组合仅用于语言服务器，紧随词法类别编号，
/// 不占用词法缓存的标志位。优先级相同时沿用原有的标准库优先顺序。
static COMBINATIONS: LazyLock<[(TokenScope, TokenScope); 3]> = LazyLock::new(|| {
    [
        ("variable.defaultLibrary", "variable.readonly"),
        ("function.defaultLibrary", "function.declaration"),
        ("method.defaultLibrary", "method.declaration"),
    ]
    .map(|(first, second)| {
        (
            TokenScope::named(first).unwrap(),
            TokenScope::named(second).unwrap(),
        )
    })
});

/// 词法细分类别数，含表示没有细分类别的零号。
const COUNT: usize = SCOPES.len() + 1;

impl TokenScope {
    /// 没有细分类别，也不属于任何语言。
    pub const PLAIN: Self = Self {
        name: 0,
        language: LanguageKey(0),
    };

    /// 返回同一细分类别属于语言 `language` 的值。
    pub fn in_language(self, language: LanguageKey) -> Self {
        Self { language, ..self }
    }

    /// 所在的语言。
    pub fn language(self) -> LanguageKey {
        self.language
    }

    /// 是否为标点。
    pub fn is_punctuation(self) -> bool {
        self.entry().is_some_and(|entry| entry.0 == "punctuation")
    }

    /// 名称是否带有修饰符。
    pub fn has_modifier(self) -> bool {
        self.entry().is_some_and(|entry| entry.0.contains('.'))
    }

    /// 上级细分类别，没有时返回 `None`。
    pub fn parent(self) -> Option<Self> {
        let parent = self.entry()?.2;
        if parent.is_empty() {
            None
        } else {
            Self::named(parent)
        }
    }

    /// 细分类别所属的类别，没有细分类别时返回 `None`。
    pub fn kind(self) -> Option<TokenKind> {
        Some(self.entry()?.1)
    }

    /// 细分类别的序号，小于 [`Self::count`]。
    pub fn index(self) -> usize {
        usize::from(self.name)
    }

    /// 包括空类别和修饰符组合在内的总数。
    pub fn count() -> usize {
        COUNT + COMBINATIONS.len()
    }

    /// 依次返回有名称的单项类别（不含空类别与组合）。
    pub fn named_scopes() -> impl Iterator<Item = Self> {
        (1..COUNT as u8).map(Self::from_index)
    }

    /// 依次返回组合及其两项选择器。组合与单项共用同一类别和普通上级。
    pub fn combinations() -> impl Iterator<Item = (Self, Self, Self)> {
        COMBINATIONS
            .iter()
            .enumerate()
            .map(|(i, &(a, b))| (Self::from_index((COUNT + i) as u8), a, b))
    }

    pub(crate) fn from_index(name: u8) -> Self {
        Self {
            name,
            language: LanguageKey(0),
        }
    }

    fn entry(self) -> Option<&'static (&'static str, TokenKind, &'static str)> {
        // 组合中两个选择器的基础类别和上级相同。
        let mut index = self.index();
        if index >= COUNT {
            index = COMBINATIONS[index - COUNT].0.index();
        }
        SCOPES.get(index.checked_sub(1)?)
    }

    fn named(name: &str) -> Option<Self> {
        let index = SCOPES.iter().position(|entry| entry.0 == name)?;
        Some(Self::from_index(index as u8 + 1))
    }
}

/// 按语言服务器的写法查找类别 `name`，点号之后可以带一个修饰符。没有对应的类别时返回 `None`。
///
/// 含义明确的常用扩展类别也能识别。
pub fn semantic_kind(name: &str) -> Option<(TokenKind, TokenScope)> {
    use TokenKind as K;
    let name = match name {
        "function.definition" => "function.declaration",
        "method.definition" => "method.declaration",
        "keyword.controlFlow" => "controlKeyword",
        name => name,
    };
    if let Some(scope) = TokenScope::named(name) {
        return Some((scope.kind()?, scope));
    }
    let kind = match name {
        "namespace" => K::Namespace,
        "type" => K::Type,
        "parameter" => K::Parameter,
        "variable" => K::Variable,
        "property" => K::Property,
        "enumMember" => K::Variant,
        "function" => K::Function,
        "macro" => K::Macro,
        "keyword" => K::Keyword,
        "comment" => K::Comment,
        "string" => K::String,
        "escape" | "stringEscapeCharacter" => K::Escape,
        "number" => K::Number,
        "operator" => K::Operator,
        "decorator" => K::Decorator,
        "attribute" => K::Attribute,
        "constant" | "const" | "static" | "constParameter" | "boolean" => K::Constant,
        "builtinAttribute" | "attributeBracket" | "derive" | "deriveHelper" => K::Attribute,
        "selfKeyword" | "selfTypeKeyword" | "pseudoKeyword" => K::Keyword,
        "procMacro" | "macroBang" => K::Macro,
        "toolModule" => K::Namespace,
        "escapeSequence" => K::Escape,
        _ => return None,
    };
    Some((kind, TokenScope::PLAIN))
}

/// 按主题和语法规则的写法查找类别 `name`，除 [`semantic_kind`] 识别的名称外还包括全部
/// [`TokenKind`]。
pub fn token_class(name: &str) -> Option<(TokenKind, TokenScope)> {
    semantic_kind(name).or_else(|| {
        let kind = KINDS
            .iter()
            .find(|entry| entry.0 == name && name != "skip")?
            .1?;
        Some((kind, TokenScope::PLAIN))
    })
}

/// 规则类别的编号：先是 [`KINDS`]，再是各细分类别。
pub(crate) fn category(name: &str) -> Option<u8> {
    let index = KINDS.iter().position(|entry| entry.0 == name).or_else(|| {
        let (_, scope) = semantic_kind(name)?;
        Some(KINDS.len() + scope.index().checked_sub(1)?)
    })?;
    u8::try_from(index).ok()
}

/// 编号 `category` 对应的类别，引擎内部使用的类别没有 [`TokenKind`]。
pub(crate) fn of_category(category: u8) -> (Option<TokenKind>, TokenScope) {
    let index = usize::from(category);
    KINDS.get(index).map_or_else(
        || {
            let scope = TokenScope::from_index((index - KINDS.len() + 1) as u8);
            (scope.kind(), scope)
        },
        |entry| (entry.1, TokenScope::PLAIN),
    )
}

/// 着色范围的标志位中存放细分类别的起始位。
const FLAG_SHIFT: u32 = 2;
const _: () = assert!(COUNT <= 1 << (u8::BITS - FLAG_SHIFT));

/// 把细分类别并入着色范围的标志位。
pub(crate) fn to_flags(scope: TokenScope) -> u8 {
    scope.name << FLAG_SHIFT
}

/// 取出 [`to_flags`] 并入的细分类别。
pub(crate) fn from_flags(flags: u8) -> TokenScope {
    TokenScope::from_index(flags >> FLAG_SHIFT)
}
