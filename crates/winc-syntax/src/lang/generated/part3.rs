//! 由 `cargo xtask syntax` 根据 `languages/` 中的定义生成，不要手动修改。

use crate::lang::Language;

/// `php` 的元数据。
pub(in crate::lang) static PHP: Language = Language {
    id: "php",
    name: "PHP",
    extensions: &["php", "phtml", "php3", "php4", "php5", "php8", "phps"],
    interpreters: &["php"],
    limn: Some(limn::lang::php),
    capitalized_types: true,
    ignore_case: true,
    line_comments: &["//", "#"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    name_sigils: &['$'],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `powershell` 的元数据。
pub(in crate::lang) static POWERSHELL: Language = Language {
    id: "powershell",
    name: "PowerShell",
    extensions: &["ps1", "psm1", "psd1"],
    interpreters: &["pwsh", "powershell"],
    limn: Some(limn::lang::powershell),
    ignore_case: true,
    line_comments: &["#"],
    block_comments: &[("<#", "#>")],
    single_quote_string: true,
    name_chars: &['-'],
    name_sigils: &['$'],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `prisma` 的元数据。
pub(in crate::lang) static PRISMA: Language = Language {
    id: "prisma",
    name: "Prisma",
    extensions: &["prisma"],
    limn: Some(limn::lang::prisma),
    capitalized_types: true,
    line_comments: &["//"],
    indent_after: &['{'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `properties` 的元数据。
pub(in crate::lang) static PROPERTIES: Language = Language {
    id: "properties",
    name: "Properties",
    extensions: &["properties"],
    limn: Some(limn::lang::ini),
    line_comments: &["#", "!"],
    single_quote_string: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `protobuf` 的元数据。
pub(in crate::lang) static PROTOBUF: Language = Language {
    id: "protobuf",
    name: "Protocol Buffers",
    extensions: &["proto"],
    limn: Some(limn::lang::proto),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `python` 的元数据。
pub(in crate::lang) static PYTHON: Language = Language {
    id: "python",
    name: "Python",
    extensions: &["py", "pyi", "pyw", "bzl", "star"],
    file_names: &[
        "SConstruct",
        "SConscript",
        "BUILD",
        "BUILD.bazel",
        "WORKSPACE",
        "WORKSPACE.bazel",
        "MODULE.bazel",
        "BUCK",
    ],
    interpreters: &["python", "pypy"],
    limn: Some(limn::lang::py),
    capitalized_types: true,
    line_comments: &["#"],
    single_quote_string: true,
    triple_quotes: true,
    string_prefixes: &["f", "b", "u", "r", "t", "rb", "br", "fr", "rf", "tr", "rt"],
    indent_after: &[':', '(', '[', '{'],
    ..crate::lang::DEFAULT
};

/// `r` 的元数据。
pub(in crate::lang) static R: Language = Language {
    id: "r",
    name: "R",
    extensions: &["r", "rprofile"],
    file_names: &[".Rprofile"],
    interpreters: &["Rscript"],
    limn: Some(limn::lang::r),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `restructuredtext` 的元数据。
pub(in crate::lang) static RESTRUCTUREDTEXT: Language = Language {
    id: "restructuredtext",
    name: "reStructuredText",
    extensions: &["rst"],
    limn: Some(limn::lang::rst),
    line_comments: &[".."],
    cjk_pairs: true,
    surround: &['*', '`'],
    indent_unit: "   ",
    ..crate::lang::DEFAULT
};

/// `ruby` 的元数据。
pub(in crate::lang) static RUBY: Language = Language {
    id: "ruby",
    name: "Ruby",
    extensions: &["rb", "rake", "gemspec", "rbi", "podspec", "jbuilder"],
    file_names: &[
        "config.ru",
        "Gemfile",
        "Rakefile",
        "Podfile",
        "Vagrantfile",
        "Brewfile",
        "Fastfile",
        "Appfile",
        "Guardfile",
        "Capfile",
        "Dangerfile",
        "Steepfile",
    ],
    interpreters: &["ruby", "jruby"],
    limn: Some(limn::lang::rb),
    capitalized_types: true,
    line_comments: &["#"],
    block_comments: &[("=begin", "=end")],
    single_quote_string: true,
    backtick_string: true,
    name_sigils: &['@', '$'],
    name_suffixes: &['?', '!'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `rust` 的元数据。
pub(in crate::lang) static RUST: Language = Language {
    id: "rust",
    name: "Rust",
    extensions: &["rs"],
    limn: Some(limn::lang::rs),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    string_prefixes: &["b", "r", "br", "c", "cr"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `sass` 的元数据。
pub(in crate::lang) static SASS: Language = Language {
    id: "sass",
    name: "Sass",
    extensions: &["sass"],
    limn: Some(limn::lang::sass),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-', '$'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `scala` 的元数据。
pub(in crate::lang) static SCALA: Language = Language {
    id: "scala",
    name: "Scala",
    extensions: &["scala", "sc"],
    interpreters: &["scala"],
    limn: Some(limn::lang::scala),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    triple_quotes: true,
    string_prefixes: &["s", "f", "raw"],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `scss` 的元数据。
pub(in crate::lang) static SCSS: Language = Language {
    id: "scss",
    name: "SCSS",
    extensions: &["scss"],
    limn: Some(limn::lang::scss),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-', '$'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `shell` 的元数据。
pub(in crate::lang) static SHELL: Language = Language {
    id: "shell",
    name: "Shell",
    extensions: &["sh", "bash", "zsh", "ksh", "ash"],
    file_names: &[
        ".bashrc",
        ".bash_profile",
        ".bash_aliases",
        ".bash_logout",
        ".zshrc",
        ".zprofile",
        ".zshenv",
        ".zlogin",
        ".zlogout",
        ".profile",
        ".envrc",
        "PKGBUILD",
        "APKBUILD",
    ],
    interpreters: &["sh", "bash", "zsh", "ksh", "dash", "ash", "mksh"],
    limn: Some(limn::lang::bash),
    line_comments: &["#"],
    single_quote_string: true,
    backtick_string: true,
    indent_after: &['{'],
    ..crate::lang::DEFAULT
};

/// `solidity` 的元数据。
pub(in crate::lang) static SOLIDITY: Language = Language {
    id: "solidity",
    name: "Solidity",
    extensions: &["sol"],
    limn: Some(limn::lang::solidity),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `sql` 的元数据。
pub(in crate::lang) static SQL: Language = Language {
    id: "sql",
    name: "SQL",
    extensions: &["sql"],
    limn: Some(limn::lang::sql),
    ignore_case: true,
    line_comments: &["--"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    string_prefixes: &["N", "E", "X", "B"],
    indent_after: &['('],
    ..crate::lang::DEFAULT
};

/// `svelte` 的元数据。
pub(in crate::lang) static SVELTE: Language = Language {
    id: "svelte",
    name: "Svelte",
    extensions: &["svelte"],
    limn: Some(limn::lang::svelte),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `svg` 的元数据。
pub(in crate::lang) static SVG: Language = Language {
    id: "svg",
    name: "SVG",
    extensions: &["svg"],
    limn: Some(limn::lang::svg),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `swift` 的元数据。
pub(in crate::lang) static SWIFT: Language = Language {
    id: "swift",
    name: "Swift",
    extensions: &["swift"],
    interpreters: &["swift"],
    limn: Some(limn::lang::swift),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    triple_quotes: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `toml` 的元数据。
pub(in crate::lang) static TOML: Language = Language {
    id: "toml",
    name: "TOML",
    extensions: &["toml"],
    file_names: &[
        "Cargo.lock",
        "Pipfile",
        "poetry.lock",
        "uv.lock",
        "pdm.lock",
    ],
    limn: Some(limn::lang::toml),
    line_comments: &["#"],
    single_quote_string: true,
    triple_quotes: true,
    indent_after: &['[', '{'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `tsv` 的元数据。
pub(in crate::lang) static TSV: Language = Language {
    id: "tsv",
    name: "TSV",
    extensions: &["tsv", "tab"],
    limn: Some(limn::lang::plain),
    ..crate::lang::DEFAULT
};

/// `tsx` 的元数据。
pub(in crate::lang) static TSX: Language = Language {
    id: "tsx",
    name: "TSX",
    extensions: &["tsx"],
    limn: Some(limn::lang::tsx),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['$'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `typescript` 的元数据。
pub(in crate::lang) static TYPESCRIPT: Language = Language {
    id: "typescript",
    name: "TypeScript",
    extensions: &["ts", "mts", "cts"],
    interpreters: &["ts-node", "tsx"],
    limn: Some(limn::lang::ts),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['$'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `typst` 的元数据。
pub(in crate::lang) static TYPST: Language = Language {
    id: "typst",
    name: "Typst",
    extensions: &["typ"],
    limn: Some(limn::lang::typst),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `verilog` 的元数据。
pub(in crate::lang) static VERILOG: Language = Language {
    id: "verilog",
    name: "Verilog",
    extensions: &["v", "vh", "sv", "svh"],
    limn: Some(limn::lang::verilog),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `vim` 的元数据。
pub(in crate::lang) static VIM: Language = Language {
    id: "vim",
    name: "Vim Script",
    extensions: &["vim"],
    file_names: &[
        ".vimrc", "_vimrc", ".gvimrc", "_gvimrc", ".exrc", "vimrc", "gvimrc",
    ],
    limn: Some(limn::lang::vim),
    line_comments: &["\""],
    single_quote_string: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `vue` 的元数据。
pub(in crate::lang) static VUE: Language = Language {
    id: "vue",
    name: "Vue",
    extensions: &["vue"],
    limn: Some(limn::lang::vue),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `wgsl` 的元数据。
pub(in crate::lang) static WGSL: Language = Language {
    id: "wgsl",
    name: "WGSL",
    extensions: &["wgsl"],
    limn: Some(limn::lang::wgsl),
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    nested_comments: true,
    indent_after: &['{', '(', '['],
    ..crate::lang::DEFAULT
};

/// `wxml` 的元数据。
pub(in crate::lang) static WXML: Language = Language {
    id: "wxml",
    name: "WXML",
    extensions: &["wxml"],
    limn: Some(limn::lang::wxml),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `wxs` 的元数据。
pub(in crate::lang) static WXS: Language = Language {
    id: "wxs",
    name: "WXS",
    extensions: &["wxs"],
    limn: Some(limn::lang::js),
    capitalized_types: true,
    line_comments: &["//"],
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    backtick_string: true,
    name_chars: &['$'],
    indent_after: &['{', '(', '['],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `wxss` 的元数据。
pub(in crate::lang) static WXSS: Language = Language {
    id: "wxss",
    name: "WXSS",
    extensions: &["wxss"],
    limn: Some(limn::lang::css),
    block_comments: &[("/*", "*/")],
    single_quote_string: true,
    names_in_strings: true,
    name_chars: &['-'],
    name_sigils: &['-'],
    indent_after: &['{'],
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};

/// `xml` 的元数据。
pub(in crate::lang) static XML: Language = Language {
    id: "xml",
    name: "XML",
    extensions: &[
        "xml",
        "plist",
        "xsd",
        "xsl",
        "xslt",
        "xaml",
        "axaml",
        "csproj",
        "fsproj",
        "vbproj",
        "vcxproj",
        "props",
        "targets",
        "nuspec",
        "resx",
        "storyboard",
        "xib",
        "xcscheme",
        "wsdl",
        "rss",
        "atom",
        "kml",
    ],
    limn: Some(limn::lang::xml),
    block_comments: &[("<!--", "-->")],
    names_in_strings: true,
    name_chars: &['-'],
    indent_after: &['{'],
    tag_indent: true,
    indent_unit: "  ",
    ..crate::lang::DEFAULT
};
