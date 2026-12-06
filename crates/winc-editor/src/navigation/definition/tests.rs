//! 转到定义的测试：各语言常见定义写法与类别、调用不算定义、注释和字符串中的写法、跨行搜索、
//! 结果排序。

use super::*;

fn finds(name: &str, line: &str) -> Option<usize> {
    Finder::new(name, false, false).unwrap().in_line(line)
}

#[test]
fn definitions_in_common_languages() {
    for (line, col) in [
        ("pub fn run(x: u8) {", 7),
        ("    let mut run = 1;", 12),
        ("struct run;", 7),
        ("def run(self):", 4),
        ("    async def run():", 14),
        ("class run:", 6),
        ("run = 3", 0),
        ("run: int = 3", 0),
        ("func run() {}", 5),
        ("func (s *Server) run() {", 17),
        ("function run(a) {", 9),
        ("export const run = () => 1;", 13),
        ("  run: function () {", 2),
        ("  async run(a, b) {", 8),
        ("  public static int run(String a) {", 20),
        ("static int run(void)", 11),
        ("int *run(int a) {", 5),
        ("#define run 1", 8),
        ("run() {", 0),
        ("run::() {", 0),
        ("    run :: struct {", 4),
        ("int run(int running)", 4),
        ("  async run(a, run) {", 8),
    ] {
        assert_eq!(finds("run", line), Some(col), "{line}");
    }
}

#[test]
fn uses_are_not_definitions() {
    for line in [
        "run();",
        "    return run(x);",
        "x = run(y)",
        "if run == 3:",
        "running = 1",
        "    run(a) + 1",
        "int x = run(3);",
        "self.run()",
        "run::member();",
        "run()",
    ] {
        assert_eq!(finds("run", line), None, "{line}");
    }
}

#[test]
fn whole_text_is_searched_line_by_line() {
    let python = winc_syntax::detect("a.py");
    let text = Rope::from_str("x = run()\r\ndef run():\r\n    run = 2\r\nrun = 1\r\n");
    let lines = |finder: &Finder| -> Vec<(usize, usize)> {
        finder
            .in_text(&text, python)
            .into_iter()
            .map(|(line, d)| (line, d.col))
            .collect()
    };
    assert_eq!(
        lines(&Finder::new("run", false, false).unwrap()),
        [(1, 4), (3, 0)]
    );
    // 在当前文件内查找（`local` 为 `true`）时，带缩进的赋值也算定义。
    let local = Finder::new("run", true, false).unwrap();
    assert_eq!(lines(&local), [(1, 4), (2, 4), (3, 0)]);
    assert_eq!(local.in_line("    run == 2"), None);
    assert!(Finder::new("a b", false, false).is_none() && Finder::new("", false, false).is_none());
}

#[test]
fn same_language_and_folder_come_first() {
    let dir = Path::new("/p/src");
    let mut paths = vec![
        Path::new("/p/a.py"),
        Path::new("/p/lib/b.rs"),
        Path::new("/p/src/c.rs"),
    ];
    paths.sort_by_key(|p| rank(p, winc_syntax::detect("a.rs"), dir));
    assert_eq!(
        paths,
        [
            Path::new("/p/src/c.rs"),
            Path::new("/p/lib/b.rs"),
            Path::new("/p/a.py")
        ]
    );
}

#[test]
fn definitions_in_more_languages() {
    for (name, line, col) in [
        ("bar", "int Foo::bar(int x) {", 9),
        ("compute", "    int compute(int x) {", 8),
        (
            "cache",
            "    private final Map<String, Integer> cache = new HashMap<>();",
            39,
        ),
        ("Name", "    public string Name { get; set; }", 18),
        ("build", "  void build(BuildContext c) {", 7),
        ("Update", "    void Update()", 9),
        ("count", "final count = 0;", 6),
        ("size", "  readonly size?: number;", 11),
        ("helper", "function M.helper(a)", 11),
        ("count", "local count = 0", 6),
        ("valid?", "  def valid?", 6),
        ("name", "  attr_reader :id, :name", 20),
        ("helper", "  defp helper(x) do", 7),
        ("Repo", "defmodule MyApp.Repo do", 16),
        ("helper", "helper :: Int -> Int", 0),
        ("helper", "helper x y = x + y", 0),
        ("helper", "let rec helper x =", 8),
        ("helper", "sub helper {", 4),
        ("x", "my $x = 1;", 4),
        ("add_tests", "FUNCTION(add_tests name)", 9),
        ("build", "build: deps", 0),
        ("users", "create table if not exists app.users (", 31),
        ("helper", "(defn helper [x]", 6),
        ("$total", "$total = 0;", 0),
    ] {
        assert_eq!(finds(name, line), Some(col), "{line}");
    }
    // 语句不是带返回类型的方法；函数名不匹配变量；`valid` 不是 `valid?`。
    for (name, line) in [
        ("save", "    return save(x) {"),
        ("Foo", "    new Foo(a) {"),
        ("total", "$total = 0;"),
        ("valid", "  def valid?"),
        ("helper", "await helper()"),
        ("helper", "export default helper(config)"),
    ] {
        assert_eq!(finds(name, line), None, "{line}");
    }
}

#[test]
fn definition_kinds() {
    let kind = |name: &str, line: &str| {
        let d = Finder::new(name, true, false)
            .unwrap()
            .definition(line)
            .unwrap();
        (d.kind, d.is_local())
    };
    assert_eq!(kind("run", "fn run() {}"), (Kind::Declaration, false));
    assert_eq!(kind("x", "    let x = 1;"), (Kind::Binding, true));
    assert_eq!(kind("x", "let x = 1;"), (Kind::Binding, false));
    assert_eq!(kind("total", "    total = 1"), (Kind::Assignment, true));
    assert_eq!(kind("x", "    x := compute()"), (Kind::Assignment, true));
    // 方法缩进在类中，但不是局部变量。
    assert_eq!(
        kind("save", "    def save(self):"),
        (Kind::Declaration, false)
    );
}

#[test]
fn definitions_in_comments_and_strings_do_not_count() {
    let rust = winc_syntax::detect("a.rs");
    let text = Rope::from_str(
        "// fn helper\n/*\nfn helper() {}\n*/\nlet s = \"fn helper\";\nfn helper() {}\n",
    );
    let found: Vec<usize> = Finder::new("helper", false, false)
        .unwrap()
        .in_text(&text, rust)
        .into_iter()
        .map(|(line, _)| line)
        .collect();
    assert_eq!(found, [5]);
    // 不区分大小写的语言：SQL 的关键字与名字写成大写时同样能找出定义。
    let sql = winc_syntax::detect("a.sql");
    let text = Rope::from_str("CREATE TABLE Users (id int);\n");
    assert_eq!(
        Finder::new("users", false, true)
            .unwrap()
            .in_text(&text, sql)
            .len(),
        1
    );
}

/// 以标点结尾的名字也逐行查找：跨行查找要把整个文件读入内存，也不搜索大文件。
#[test]
fn names_ending_in_punctuation_are_searched_by_line() {
    use crate::editing::search::{Matcher, Options};

    let query = query("valid?", false);
    let options = Options {
        case_sensitive: true,
        whole_word: false,
        regex: true,
    };
    assert!(!Matcher::new(&query.text, options).unwrap().is_multiline());
    assert_eq!(finds("valid?", "def valid?"), Some(4));
    assert_eq!(finds("valid?", "def valid? x"), Some(4));
    assert_eq!(finds("valid?", "def valid?x"), None);
}

/// 嵌入式 C 工程的常见声明：枚举成员、`typedef` 类型、结构体成员、函数指针、全局变量、形参与
/// 局部变量。
const EMBEDDED_C: &str = "\
typedef enum
{
    STATE_IDLE = 0,
    STATE_RUN,          // 运行
    STATE_MAX
} app_state_t;

typedef struct {
    uint8_t  buf[64];
    uint16_t len;
    void (*on_rx)(uint8_t byte);
    unsigned ready : 1;
} uart_ctx_t;

typedef void (*uart_cb_t)(uint8_t);
typedef unsigned char u8;
uint32_t g_tick;
extern volatile uint32_t g_ticks;
uint8_t *p_buf;
char **pp;
static uart_ctx_t s_ctx;
static const char *names[] = { \"a\" };
struct node *next;

static void uart_send(const uint8_t *data, uint16_t size)
{
    uart_ctx_t cfg = {0};
    for (int k = 0; k < size; k++) {
        cfg.buf[k] = data[k];
    }
    if (cfg.len > STATE_RUN) { }
    configure(
        STATE_IDLE,
        size
    );
    return cfg;
}
";

/// 返回 `name` 在 [`EMBEDDED_C`] 中各处定义的（行号，列号，类别）；`local` 见 [`Finder::new`]。
fn c_definitions(name: &str, local: bool) -> Vec<(usize, usize, Kind)> {
    let text = Rope::from_str(EMBEDDED_C);
    let finder = Finder::new(name, local, false).unwrap();
    finder
        .in_text(&text, winc_syntax::detect("a.c"))
        .into_iter()
        .map(|(line, d)| (line, d.col, d.kind))
        .collect()
}

#[test]
fn c_declarations_are_definitions() {
    use Kind::{Binding, Declaration, Parameter};
    for (name, line, col, kind) in [
        ("STATE_IDLE", 2, 4, Declaration),
        ("STATE_RUN", 3, 4, Declaration),
        ("STATE_MAX", 4, 4, Declaration),
        ("app_state_t", 5, 2, Declaration),
        ("buf", 8, 13, Declaration),
        ("len", 9, 13, Declaration),
        ("on_rx", 10, 11, Declaration),
        ("ready", 11, 13, Declaration),
        ("uart_ctx_t", 12, 2, Declaration),
        ("uart_cb_t", 14, 15, Declaration),
        ("u8", 15, 22, Declaration),
        ("g_tick", 16, 9, Declaration),
        ("g_ticks", 17, 25, Declaration),
        ("p_buf", 18, 9, Declaration),
        ("pp", 19, 7, Declaration),
        ("s_ctx", 20, 18, Declaration),
        ("names", 21, 19, Binding),
        ("next", 22, 13, Declaration),
    ] {
        assert_eq!(c_definitions(name, false), [(line, col, kind)], "{name}");
    }
    // 只在当前文件内查找时，形参和局部变量也算定义，且是局部的。
    for (name, line, col, kind) in [
        ("data", 24, 37, Parameter),
        ("size", 24, 52, Parameter),
        ("cfg", 26, 15, Binding),
        ("k", 27, 13, Binding),
    ] {
        assert_eq!(
            definitions("a.c", name, EMBEDDED_C, true),
            [(line, col, kind, true)],
            "{name}"
        );
        assert!(c_definitions(name, false).is_empty(), "{name}");
    }
}

#[test]
fn c_type_uses_and_statements_are_not_definitions() {
    // `static uart_ctx_t s_ctx;` 中的 `uart_ctx_t`、`struct node *next;` 中的 `node`。
    assert_eq!(c_definitions("uart_ctx_t", true).len(), 1);
    assert!(c_definitions("node", true).is_empty());
    assert!(c_definitions("uint8_t", true).is_empty());
    // `configure(` 之后逐行书写的实参不在 `enum` 块内。
    assert_eq!(
        c_definitions("STATE_IDLE", true),
        [(2, 4, Kind::Declaration)]
    );
    for line in [
        "    return cfg;",
        "    goto out;",
        "    a * b;",
        "    x & y;",
        "import foo;",
    ] {
        for name in ["cfg", "out", "b", "y", "foo"] {
            assert_eq!(finds(name, line), None, "{line}");
        }
    }
    // 只看一行时不检查上下文，单独一个名字的一行按枚举成员算。
    assert_eq!(finds("STATE_RUN", "    STATE_RUN,"), Some(4));
    assert_eq!(finds("A", "enum { A, B };"), Some(7));
    assert_eq!(finds("B", "typedef enum { A = 1, B } ab_t;"), Some(22));
}

#[test]
fn member_access_gives_the_receiver_type() {
    let java = "class LoginController {
    private final LoginService loginService;
    @Autowired
    private Map<String, Handler> handlers;
    public Result loginVerify(AppToken appToken, String loginToken) {
        validate(loginToken);
        var cache = new TokenCache(appToken);
        cache.put(loginToken);
        this.loginVerify(appToken, loginToken);
        handlers.get(loginToken);
        return Help.ok(loginService.loginVerify(appToken, this.loginService.loginVerify()));
    }
}
";
    let text = Rope::from_str(java);
    let at = |line: usize, word: &str, nth: usize| {
        let content = text.line(line).to_string();
        let byte = content.match_indices(word).nth(nth).unwrap().0;
        let col = content[..byte].chars().count();
        // 光标在名字开头、中间和末尾时结果相同。
        let found = receiver_type(&text, line, col, word);
        assert_eq!(receiver_type(&text, line, col + 1, word), found);
        assert_eq!(
            receiver_type(&text, line, col + word.chars().count(), word),
            found
        );
        found
    };
    assert_eq!(at(10, "loginVerify", 0).as_deref(), Some("LoginService"));
    assert_eq!(at(10, "loginVerify", 1).as_deref(), Some("LoginService"));
    assert_eq!(at(7, "put", 0).as_deref(), Some("TokenCache"));
    assert_eq!(at(9, "get", 0).as_deref(), Some("Map"));
    assert_eq!(at(10, "ok", 0).as_deref(), Some("Help"));
    // 指当前对象的接收者、不是成员访问的名字、声明处的名字。
    assert_eq!(at(8, "loginVerify", 0), None);
    assert_eq!(at(5, "validate", 0), None);
    assert_eq!(at(4, "loginVerify", 0), None);

    for (source, word, expected) in [
        (
            "let store: &mut Store = open();\nstore.save();\n",
            "save",
            Some("Store"),
        ),
        (
            "let store = Store::open();\nstore.save();\n",
            "save",
            Some("Store"),
        ),
        ("Store::open();\n\n", "open", Some("Store")),
        ("store = Store()\nstore.save()\n", "save", Some("Store")),
        (
            "val store: Store? = null\nstore?.save()\n",
            "save",
            Some("Store"),
        ),
        (
            "Store *store = open();\nstore->save();\n",
            "save",
            Some("Store"),
        ),
        (
            "store.save()\nconst store = new Store()\n",
            "save",
            Some("Store"),
        ),
        ("self.save()\nSelf::save()\n", "save", None),
        ("store = make()\nstore.save()\n", "save", None),
        ("make().save()\n\n", "save", None),
    ] {
        let text = Rope::from_str(source);
        let line = source
            .lines()
            .position(|l| l.contains(&format!("{word}(")))
            .unwrap();
        let content = text.line(line).to_string();
        let col = content.find(word).unwrap();
        assert_eq!(
            receiver_type(&text, line, col, word).as_deref(),
            expected,
            "{source:?}"
        );
    }

    let stem = |name: &str| named_after(Path::new(name), "LoginService");
    assert_eq!(stem("src/LoginService.java"), Some(true));
    assert_eq!(stem("src/LoginServiceImpl.java"), Some(false));
    assert_eq!(stem("src/DefaultLoginService.kt"), Some(false));
    assert_eq!(stem("src/UserService.java"), None);
}

#[test]
fn method_declarations_without_a_body_are_definitions() {
    for (line, col) in [
        ("    Token run(String token);", 10),
        ("    Token run();", 10),
        (
            "    List<Token> run(@NotNull final String token, int limit) throws IOException;",
            16,
        ),
        ("    Map<String, List<Token>> run(String... tokens);", 29),
        ("    std::string run(const std::string& token) const;", 16),
        ("    Token* run(Token *token);", 11),
        ("    Token[] run(Token[] tokens);", 12),
    ] {
        assert_eq!(finds("run", line), Some(col), "{line}");
    }
    // 语句、带实参的对象构造和调用不算。
    for line in [
        "    return run(Token token);",
        "    await run();",
        "    co_await run();",
        "    Guard run(mutex);",
        "    Guard run(mutex, other);",
        "    Token token = run(String);",
        "    other.run(Token token);",
        "    run(Token token);",
        "Token run(String token);",
    ] {
        assert_eq!(finds("run", line), None, "{line}");
    }
}

/// 不写返回类型的函数写法：C 和 Objective-C 中是后接代码块的宏调用，其他语言中是方法和函数。
/// 返回类型单独写在上一行的 C 函数定义（`static int` 换行 `parse(…) {`）仍算定义。
#[test]
fn untyped_functions_are_macro_calls_in_c() {
    let call = "    each_index(i, n) {\n";
    let split = "static int\neach_index(int i, int n) {\n";
    for (text, file, defined) in [
        (call, "main.c", false),
        (call, "loop.h", false),
        (call, "main.m", false),
        (call, "widget.cpp", true),
        (call, "widget.js", true),
        (split, "main.c", true),
        ("struct node *\neach_index(void) {\n", "list.c", true),
        ("}\neach_index(i, n) {\n", "main.c", false),
        ("x = f(a);\neach_index(i, n) {\n", "main.c", false),
        ("#endif\neach_index(i, n) {\n", "main.c", false),
        ("    int\neach_index(i, n) {\n", "main.c", false),
        ("else\neach_index(i, n) {\n", "main.c", false),
    ] {
        let finder = Finder::new("each_index", false, false).unwrap();
        let found = finder.in_text(&Rope::from_str(text), winc_syntax::detect(file));
        assert_eq!(!found.is_empty(), defined, "{file}: {text:?}");
    }
}

/// 返回类型单独写在上一行的 C 系函数定义和原型：左花括号和形参可以在下一行，返回类型可以是
/// 任意类型，行末可以带注释。非 C 系语言中不算。
#[test]
fn c_functions_with_the_return_type_above() {
    for (text, file, defined) in [
        ("int\nadd(int a, int b)\n{\n", "main.c", true),
        (
            "static uart_err_t\nadd(uart_ctx_t *ctx,\n    void *buf)\n{\n",
            "uart.c",
            true,
        ),
        ("const std::string &\nadd(void)\n{\n", "widget.cpp", true),
        ("std::vector<int>\nadd(int n)\n{\n", "widget.cpp", true),
        ("int /* 导出 */\nadd(int a, int b);\n", "math.h", true),
        ("int\nadd(a, b)\n", "main.py", false),
    ] {
        let finder = Finder::new("add", false, false).unwrap();
        let found = finder.in_text(&Rope::from_str(text), winc_syntax::detect(file));
        assert_eq!(!found.is_empty(), defined, "{file}: {text:?}");
    }
}

/// 返回公共查找入口给出的完整定义列表：行、列、类别以及是否仅在函数内可见。
fn definitions(file: &str, name: &str, text: &str, local: bool) -> Vec<(usize, usize, Kind, bool)> {
    let language = winc_syntax::detect(file);
    Finder::new(name, local, language.ignore_case)
        .unwrap()
        .in_text(&Rope::from_str(text), language)
        .into_iter()
        .map(|(line, d)| (line, d.col, d.kind, d.is_local()))
        .collect()
}

/// 跨语言非声明上下文不误判为定义，同时保留相近的真实声明并核对准确位置。
#[test]
fn non_declaration_keyword_contexts_are_rejected_across_languages() {
    let cases = [
        // TypeScript：单行、多行、换行 `{`、注释/CRLF 分隔的导入和重导出均不算定义。
        (
            "a.ts",
            "Branded",
            "import { a, type Branded } from './x'\n",
            None,
        ),
        (
            "a.ts",
            "Branded",
            "import type { Branded } from './x'\n",
            None,
        ),
        ("a.ts", "Branded", "import type Branded from './x'\n", None),
        (
            "a.ts",
            "Branded",
            "export { a, type Branded } from './x'\n",
            None,
        ),
        (
            "a.ts",
            "Branded",
            "import {\n    a,\n    type Branded,\n} from './x'\n",
            None,
        ),
        (
            "a.ts",
            "Branded",
            "export {\n    type Branded,\n} from './x'\n",
            None,
        ),
        (
            "a.ts",
            "Branded",
            "import\r\n\r\n/* sep */\r\n{\r\n  type Branded,\r\n} from './x'\r\n",
            None,
        ),
        (
            "a.ts",
            "Branded",
            "export\n\n// sep\n{ type Branded };\n",
            None,
        ),
        (
            "a.ts",
            "Branded",
            "/* { */ import { type Branded } from './x'\n",
            None,
        ),
        // TypeScript：真实声明、闭合导入后声明与命名空间声明仍算定义。
        (
            "a.ts",
            "Branded",
            "export type Branded<B extends string> = string\n",
            Some((0, 12)),
        ),
        (
            "a.ts",
            "Branded",
            "export declare type Branded = string\n",
            Some((0, 20)),
        ),
        (
            "a.ts",
            "Branded",
            "export namespace Brand {\n    export type Branded = string\n}\n",
            Some((1, 16)),
        ),
        (
            "a.ts",
            "Branded",
            "import { a } from \"{\"; type Branded = string\n",
            Some((0, 28)),
        ),
        (
            "a.ts",
            "Branded",
            "import {\n    a,\n} from './x'; type Branded = string\n",
            Some((2, 19)),
        ),
        (
            "a.ts",
            "Foo",
            "export default class Foo {}\n",
            Some((0, 21)),
        ),
        // Rust：生命周期与裸指针不算定义，属性、可见性与关联类型仍算定义。
        ("a.rs", "Branded", "fn f(s: &'static Branded) {}\n", None),
        ("a.rs", "Branded", "fn g(p: *const Branded) {}\n", None),
        ("a.rs", "foo", "pub(crate) fn foo() {}\n", Some((0, 14))),
        ("a.rs", "foo", "#[inline] pub fn foo() {}\n", Some((0, 17))),
        (
            "a.rs",
            "Item",
            "impl Iterator for S { type Item = u8; }\n",
            Some((0, 27)),
        ),
        (
            "a.rs",
            "Item",
            "trait T { type Item: Bound; }\n",
            Some((0, 15)),
        ),
        // C / C++：using namespace、friend（含 template 前缀）、泛型参数、cast 与 sizeof。
        ("a.cpp", "std", "using namespace std;\n", None),
        ("a.cpp", "Foo", "friend class Foo;\n", None),
        (
            "a.cpp",
            "Foo",
            "template <typename T> friend class Foo;\n",
            None,
        ),
        ("a.cpp", "T", "template <class T>\n", None),
        (
            "a.cpp",
            "Branded",
            "return static_cast<class Branded*>(v);\n",
            None,
        ),
        ("a.c", "Branded", "return sizeof(struct Branded);\n", None),
        (
            "a.cpp",
            "Foo",
            "template <typename T> class Foo {};\n",
            Some((0, 28)),
        ),
        (
            "a.cpp",
            "payload",
            "struct Drop {};\nDrop payload;\n",
            Some((1, 5)),
        ),
        ("a.c", "value", "int const *value;\n", Some((0, 11))),
        (
            "a.rs",
            "INNER",
            "thread_local!(static INNER: usize = 0);\n",
            Some((0, 21)),
        ),
        // Go / Shell 主力语言关键字冲突与通用非声明上下文。
        (
            "a.go",
            "Branded",
            "type Packet struct { data Branded }\n",
            None,
        ),
        (
            "a.sh",
            "helper",
            "helper() { :; }\ntype helper\n",
            Some((0, 0)),
        ),
        ("A.java", "Branded", "import static Acme.Branded;\n", None),
        (
            "A.java",
            "Foo",
            "public @Deprecated class Foo {}\n",
            Some((0, 25)),
        ),
        (
            "A.java",
            "Foo",
            "public /* note */ class Foo {}\n",
            Some((0, 24)),
        ),
        ("A.cs", "Branded", "using static Acme.Branded;\n", None),
        (
            "a.swift",
            "NSObject",
            "import class Foundation.NSObject\n",
            None,
        ),
        ("a.php", "Branded", "use function App\\Branded;\n", None),
        ("a.php", "Branded", "use ns\\{ function Branded };\n", None),
        ("a.php", "foo", "<?php function foo() {}\n", Some((0, 15))),
        ("a.sql", "Branded", "DROP TYPE Branded;\n", None),
        ("a.sql", "foo", "ALTER FUNCTION foo();\n", None),
        (
            "a.sql",
            "add_one",
            "CREATE OR ALTER FUNCTION dbo.add_one() RETURNS INT\n",
            Some((0, 29)),
        ),
    ];
    for (file, name, text, expected) in cases {
        let got: Vec<_> = definitions(file, name, text, false)
            .into_iter()
            .map(|(line, col, _, _)| (line, col))
            .collect();
        let want: Vec<_> = expected.into_iter().collect();
        assert_eq!(got, want, "{file} ({name}): {text:?}");
    }
    // 单行接口 `in_line` 同样排除导入与友元并命中真实声明。
    assert_eq!(finds("Branded", "import { type Branded } from './x'"), None);
    assert_eq!(
        finds("Foo", "template <typename T> friend class Foo;"),
        None
    );
    assert_eq!(finds("Branded", "export type Branded = string"), Some(12));
}

/// 对象字面量属性、成员回调和嵌套表达式中的具名函数/类仍识别为定义；非类表达式被拒。
#[test]
fn declarations_in_objects_callbacks_and_expressions() {
    let cases = [
        (
            "a.js",
            "pick",
            "const o = { select: function pick(x) { return pick(x); } };\n",
            Some((0, 29)),
        ),
        (
            "a.js",
            "make",
            "const o = {\n  from: function make(x) { return make(x); }\n};\n",
            Some((1, 17)),
        ),
        (
            "a.js",
            "run",
            "const o = { delete: function run() {}, use: function keep() {} };\n",
            Some((0, 29)),
        ),
        (
            "a.js",
            "normalize",
            "Array.from([1], function normalize(x) { return normalize(x); });\n",
            Some((0, 25)),
        ),
        ("a.js", "f", "obj.use(function f() {});\n", Some((0, 17))),
        (
            "a.js",
            "recur",
            "use(function recur(n) { return recur(n); });\n",
            Some((0, 13)),
        ),
        ("a.js", "f", "(function f() {})()\n", Some((0, 10))),
        (
            "a.js",
            "pick",
            "const f = ok ? function pick() {} : null;\n",
            Some((0, 24)),
        ),
        (
            "a.js",
            "Foo",
            "const c = (class Foo extends Bar {});\n",
            Some((0, 17)),
        ),
        (
            "a.js",
            "Foo",
            "const x = flag < 4 ? class Foo {} : null;\n",
            Some((0, 27)),
        ),
        ("a.js", "Foo", "call(a < b, class Foo {});\n", Some((0, 18))),
        ("a.js", "Foo", "call(class Foo);\n", None),
        (
            "a.ts",
            "Foo",
            "const c = (class Foo<T> implements I {});\n",
            Some((0, 17)),
        ),
    ];
    for (file, name, text, expected) in cases {
        let got: Vec<_> = definitions(file, name, text, false)
            .into_iter()
            .map(|(line, col, _, _)| (line, col))
            .collect();
        let want: Vec<_> = expected.into_iter().collect();
        assert_eq!(got, want, "{file} ({name}): {text:?}");
    }
}

/// 函数内局部 `type` 别名保持局部作用域；命名空间 `export type` 保持全局声明。
#[test]
fn type_aliases_preserve_local_and_namespace_scope() {
    use Kind::{Binding, Declaration};
    let local_ts = "function a() {\n  type Branded = string;\n  const x: Branded = '';\n}\n";
    assert_eq!(
        definitions("a.ts", "Branded", local_ts, true),
        [(1, 7, Binding, true)]
    );
    let ns_ts = "namespace N {\n  export type Branded = string;\n}\n";
    assert_eq!(
        definitions("a.ts", "Branded", ns_ts, true),
        [(1, 14, Declaration, false)]
    );
    let c_local_const = "void f(void) {\n  int const value = 1;\n}\n";
    assert_eq!(
        definitions("a.c", "value", c_local_const, true),
        [(1, 12, Binding, true)]
    );
}

/// 注释、跨行字符串、同行较早候选和长导入/导出列表不会伪造或遮蔽真实定义。
#[test]
fn comments_strings_and_long_lists_keep_only_real_definitions() {
    // 跨行块注释（含超 256 行）、模板字符串、Python 三引号和 Ruby `%q{}` 不算定义。
    let long_comment = format!(
        "/*\n{}const s = `\n*/\ntype Target = string;\n",
        "padding\n".repeat(300)
    );
    for (file, name, text, expected) in [
        ("a.ts", "Target", long_comment.as_str(), vec![(303, 5)]),
        (
            "a.ts",
            "Target",
            "const s = `\ntype Target = string;\n`;\ntype Target = number;\n",
            vec![(3, 5)],
        ),
        (
            "a.py",
            "target",
            "\"\"\"\ndef target(): pass\n\"\"\"\ndef target(): pass\n",
            vec![(3, 4)],
        ),
        (
            "a.rb",
            "target",
            "s = %q{def target; end}\ndef target; end\n",
            vec![(1, 4)],
        ),
        // 同行较早候选被拒后，仍能命中后面的真实定义。
        (
            "a.ts",
            "Branded",
            "export { type Branded }; type Branded = string\n",
            vec![(0, 30)],
        ),
        (
            "a.ts",
            "Foo",
            "/* type Foo = ignored; */ type Foo = string;\n",
            vec![(0, 31)],
        ),
        (
            "a.ts",
            "Branded",
            "import {\n  /* } */ type Branded,\n} from './x';\nexport type Branded = string;\n",
            vec![(3, 12)],
        ),
    ] {
        let got: Vec<_> = definitions(file, name, text, false)
            .into_iter()
            .map(|(line, col, _, _)| (line, col))
            .collect();
        assert_eq!(got, expected, "{file} ({name})");
    }

    // 超长多行 import / export 列表（300 行）不误判为定义，文件末尾的真声明仍被找到。
    for kw in ["import", "export"] {
        let text = format!(
            "{kw} {{\n{}  type Branded,\n}} from './x';\nexport type Branded = string;",
            "  item,\n".repeat(300)
        );
        let got: Vec<_> = definitions("a.ts", "Branded", &text, false)
            .into_iter()
            .map(|(line, col, _, _)| (line, col))
            .collect();
        assert_eq!(got, [(303, 12)], "{kw}");
    }
}
