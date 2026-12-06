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
        let found = c_definitions(name, true);
        assert_eq!(found, [(line, col, kind)], "{name}");
        let definition = Definition {
            col,
            kind,
            indented: line != 24,
        };
        assert!(definition.is_local(), "{name}");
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

/// 跨语言非声明上下文中的关键字不误判为定义，同时保留各语言的合法声明与局部变量语义。
#[test]
fn non_declaration_keyword_contexts_are_rejected_across_languages() {
    let cases: &[(&str, &str, &str, bool)] = &[
        // TypeScript：单行与多行导入、重导出以及带注释的导入不算定义。
        (
            "types.ts",
            "Branded",
            "import { brandString, type Branded } from '@pkg/brand'\n",
            false,
        ),
        (
            "types.ts",
            "Branded",
            "import type Branded from '@pkg/brand'\n",
            false,
        ),
        (
            "types.ts",
            "Branded",
            "export { brandString, type Branded } from '@pkg/brand'\n",
            false,
        ),
        (
            "types.ts",
            "Branded",
            "import {\n    brandString,\n    type Branded,\n} from '@pkg/brand'\n",
            false,
        ),
        (
            "types.ts",
            "Branded",
            "export {\n    type Branded,\n} from '@pkg/brand'\n",
            false,
        ),
        (
            "types.ts",
            "Branded",
            "/* { */ import { type Branded } from '@pkg/brand'\n",
            false,
        ),
        (
            "types.ts",
            "Branded",
            "/* https://example.com */ import { type Branded } from '@pkg/brand'\n",
            false,
        ),
        // TypeScript：真正声明、同行关闭列表后声明与命名空间内声明仍算定义。
        (
            "index.ts",
            "Branded",
            "export type Branded<B extends string> = string & { readonly [BRAND]: B }\n",
            true,
        ),
        (
            "index.ts",
            "Branded",
            "export declare type Branded = string\n",
            true,
        ),
        (
            "index.ts",
            "Branded",
            "export namespace Brand {\n    export type Branded = string\n}\n",
            true,
        ),
        (
            "index.ts",
            "Branded",
            "import { a } from \"{\"; type Branded = string\n",
            true,
        ),
        (
            "index.ts",
            "Branded",
            "import {\n    a,\n} from './x'; type Branded = string\n",
            true,
        ),
        ("index.ts", "Foo", "export default class Foo {}\n", true),
        // Rust：生命周期与裸指针不算定义，属性、可见性与关联类型仍算定义。
        ("a.rs", "Branded", "fn f(s: &'static Branded) {}\n", false),
        ("a.rs", "Branded", "fn g(p: *const Branded) {}\n", false),
        ("a.rs", "foo", "pub(crate) fn foo() {}\n", true),
        ("a.rs", "foo", "#[inline] pub fn foo() {}\n", true),
        (
            "a.rs",
            "Item",
            "impl Iterator for S { type Item = u8; }\n",
            true,
        ),
        ("a.rs", "Item", "trait T { type Item: Bound; }\n", true),
        // C / C++：using namespace、friend、template、static_cast、sizeof 不算定义。
        ("a.cpp", "std", "using namespace std;\n", false),
        ("a.cpp", "Foo", "friend class Foo;\n", false),
        ("a.cpp", "T", "template <class T>\n", false),
        (
            "a.cpp",
            "Branded",
            "return static_cast<class Branded*>(v);\n",
            false,
        ),
        ("a.c", "Branded", "return sizeof(struct Branded);\n", false),
        // Java / C# / Swift / PHP / Haskell / Go / Elixir / Shell / SQL。
        ("A.java", "Branded", "import static Acme.Branded;\n", false),
        ("A.java", "Foo", "public @Deprecated class Foo {}\n", true),
        ("A.java", "Foo", "public /* note */ class Foo {}\n", true),
        ("A.cs", "Branded", "using static Acme.Branded;\n", false),
        ("A.cs", "Branded", "void F(object Branded) {}\n", false),
        (
            "A.cs",
            "Branded",
            "    public object Branded { get; set; }\n",
            true,
        ),
        (
            "a.swift",
            "NSObject",
            "import class Foundation.NSObject\n",
            false,
        ),
        (
            "a.swift",
            "payload",
            "func f(data payload: Data) {}\n",
            false,
        ),
        ("a.php", "Branded", "use function App\\Branded;\n", false),
        ("a.php", "Branded", "use ns\\{ function Branded };\n", false),
        ("a.php", "foo", "<?php function foo() {}\n", true),
        ("A.hs", "Branded", "import M (type Branded)\n", false),
        (
            "A.hs",
            "Branded",
            "import M (\n    type Branded,\n)\n",
            false,
        ),
        (
            "A.hs",
            "Branded",
            "module Lib (\n    type Branded,\n) where\n",
            false,
        ),
        ("a.go", "Branded", "func f(data Branded) {}\n", false),
        (
            "a.go",
            "Branded",
            "type Packet struct { data Branded }\n",
            false,
        ),
        ("a.ex", "item", "Enum.map(xs, fn item -> item end)\n", false),
        ("a.sh", "Branded", "type Branded\n", false),
        ("a.sql", "Branded", "DROP TYPE Branded;\n", false),
        ("a.sql", "foo", "ALTER FUNCTION foo();\n", false),
        ("a.sql", "Branded", "SELECT data Branded FROM t;\n", false),
        ("a.sql", "Foo", "TYPE Foo IS TABLE OF VARCHAR2(20);\n", true),
        ("a.sql", "foo", "WITH foo(id) AS (SELECT 1)\n", true),
        // Lisp / Julia / Ruby / Lua / JS 合法声明不被误杀。
        ("a.clj", "foo", "(def foo 1)\n", true),
        ("a.clj", "foo", "(do (def foo 1))\n", true),
        ("a.clj", "foo", "(def bar 1) (def foo 2)\n", true),
        ("a.clj", "Foo", "(defprotocol Foo (bar [this]))\n", true),
        ("a.js", "foo", "register(function foo() {})\n", true),
        (
            "a.js",
            "foo",
            "register(a, async function foo() {})\n",
            true,
        ),
        (
            "a.js",
            "foo",
            "register(flag ? function foo() {} : null);\n",
            true,
        ),
        (
            "a.js",
            "foo",
            "const cb = flag < 4 ? function foo() {} : null;\n",
            true,
        ),
        ("a.js", "Foo", "register(class Foo {});\n", true),
        (
            "a.js",
            "Foo",
            "const ctor = register(class Foo extends Base {});\n",
            true,
        ),
        ("a.js", "Foo", "register(class Foo /* note */ {});\n", true),
        ("a.js", "Foo", "register(class Foo\n{});\n", true),
        ("a.ts", "Foo", "register(class Foo<T> {});\n", true),
        (
            "a.ts",
            "Foo",
            "register(class Foo implements Bar {});\n",
            true,
        ),
        (
            "a.js",
            "Foo",
            "const C = flag < 4 ? class Foo {} : null;\n",
            true,
        ),
        (
            "a.js",
            "foo",
            "register(() => { function foo() {} });\n",
            true,
        ),
        ("a.js", "Foo", "register(() => { class Foo {} });\n", true),
        ("a.clj", "foo", "(when (< x 3) (def foo 1))\n", true),
        (
            "a.lua",
            "foo",
            "local s = [[ ( ]]; function foo() end\n",
            true,
        ),
        ("a.jl", "Foo", "mutable struct Foo\n", true),
        ("a.rb", "import", "import = 1\n", true),
        ("a.lua", "import", "import = function() end\n", true),
        // PHP 混合分组 use 与 Haskell 多行导出列表（含 data/class/newtype/module）不被 C 规则复活。
        ("a.php", "foo", "use ns\\{\n  function foo,\n};\n", false),
        ("a.php", "BAR", "use ns\\{\n  const BAR,\n};\n", false),
        ("a.php", "Baz", "use ns\\{\n  class Baz,\n};\n", false),
        ("A.hs", "Foo", "module M (\n  data Foo,\n) where\n", false),
        ("A.hs", "Bar", "module M (\n  class Bar,\n) where\n", false),
        (
            "A.hs",
            "Baz",
            "module M (\n  newtype Baz,\n) where\n",
            false,
        ),
        ("A.hs", "Sub", "module M (\n  module Sub,\n) where\n", false),
        // 导入头与独立 `{` 之间有注释或空行、裸换行 import 与 C++20 requires / 顶格 C# object。
        (
            "a.ts",
            "Foo",
            "import\n// separator\n{\n  type Foo,\n} from './x';\n",
            false,
        ),
        ("a.ts", "Foo", "export\n\n{\n  type Foo,\n};\n", false),
        ("a.ts", "Foo", "import\n  type Foo from './x';\n", false),
        (
            "a.cpp",
            "Foo",
            "template<typename T> requires (sizeof(T) < 4) class Foo {};\n",
            true,
        ),
        ("A.cs", "X", "object X;\n", true),
        ("A.cs", "X", "object X = new object();\n", true),
    ];

    for &(file, name, text, expected) in cases {
        let finder = Finder::new(name, false, winc_syntax::detect(file).ignore_case).unwrap();
        let found = finder.in_text(&Rope::from_str(text), winc_syntax::detect(file));
        assert_eq!(
            !found.is_empty(),
            expected,
            "{file} ({name}): {text:?} -> {found:?}"
        );
    }

    // 超过 64 行的长多行 import 列表仍正确排除（不误判为定义）。
    let ts = winc_syntax::detect("a.ts");
    let mut long_import = String::from("import {\n");
    for i in 0..100 {
        long_import.push_str(&format!("  item{i},\n"));
    }
    long_import.push_str("  type Branded,\n} from './x';\n");
    assert!(
        Finder::new("Branded", false, false)
            .unwrap()
            .in_text(&Rope::from_str(&long_import), ts)
            .is_empty()
    );

    // 同行较早候选（重导出或块注释）被拒后，仍能命中该行后面的真实定义。
    let line = "export { type Branded }; type Branded = string\n";
    let found = Finder::new("Branded", false, false)
        .unwrap()
        .in_text(&Rope::from_str(line), ts);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1.col, 30);

    let after_comment = "/* type Foo = ignored; */ type Foo = string;\n";
    let found = Finder::new("Foo", false, false)
        .unwrap()
        .in_text(&Rope::from_str(after_comment), ts);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1.col, 31);

    // C# 局部变量 `object state = ...` 与大写类型 `Type` 形参/绑定均保持原语义。
    let cs = winc_syntax::detect("A.cs");
    let local_cs = Finder::new("state", true, false)
        .unwrap()
        .in_text(&Rope::from_str("    object state = new object();\n"), cs);
    assert_eq!(local_cs.len(), 1);
    assert_eq!(local_cs[0].1.kind, Kind::Binding);
    assert!(local_cs[0].1.is_local());

    let cs_type_param = Finder::new("value", true, false)
        .unwrap()
        .in_text(&Rope::from_str("void F(Type value) {}\n"), cs);
    assert_eq!(cs_type_param.len(), 1);
    assert_eq!(cs_type_param[0].1.kind, Kind::Parameter);

    let cs_type_bind = Finder::new("value", true, false)
        .unwrap()
        .in_text(&Rope::from_str("    Type value = typeof(Foo);\n"), cs);
    assert_eq!(cs_type_bind.len(), 1);
    assert_eq!(cs_type_bind[0].1.kind, Kind::Binding);

    // C 函数形参不被前面的函数名或前一个参数名（`print`、`from`）误杀。
    let c = winc_syntax::detect("a.c");
    let p1 = Finder::new("count", true, false)
        .unwrap()
        .in_text(&Rope::from_str("void print(int count) {}\n"), c);
    assert_eq!(p1.len(), 1);
    assert_eq!(p1[0].1.kind, Kind::Parameter);
    let p2 = Finder::new("size", true, false)
        .unwrap()
        .in_text(&Rope::from_str("void copy(int from, int size) {}\n"), c);
    assert_eq!(p2.len(), 1);
    assert_eq!(p2[0].1.kind, Kind::Parameter);
}

/// 属性测试：词法干扰透明性、嵌套属性透明性与定义/用法互斥性在组合矩阵下始终成立。
#[test]
fn definition_context_invariants_hold_under_perturbations() {
    use super::super::usages::Filter;

    // 属性 1：在合法声明前插入任意注释/字符串/模板/正则干扰，不应丢失定义。
    let ts = winc_syntax::detect("a.ts");
    let noise_prefixes = [
        "",
        "/* { */ ",
        "/* import { */ ",
        "/* https://example.com */ ",
        "/* type Target = 0; */ ",
        "/*\nimport {\n*/\n",
        "const s = `(`; ",
        "const r = /[(]/; ",
    ];
    let ts_decls = [
        "type Target = string;\n",
        "export type Target = string;\n",
        "export declare type Target = number;\n",
        "function Target() {}\n",
        "export class Target {}\n",
    ];
    let finder = Finder::new("Target", false, false).unwrap();
    let filter = Filter::new("Target", ts).unwrap();
    let search_re = regex::Regex::new(&query("Target", false).text).unwrap();

    for noise in noise_prefixes {
        for decl in ts_decls {
            let src = format!("{noise}{decl}");
            let rope = Rope::from_str(&src);
            let defs = finder.in_text(&rope, ts);
            assert_eq!(defs.len(), 1, "干扰不应丢定义: {src:?}");
            let (def_line, def) = defs[0];

            // 属性 2：定义位置绝不被 Filter::usages 判作普通用法。
            assert_eq!(
                filter.usages(ts, &rope, &[(def_line, def.col)]),
                [false],
                "定义与用法必须互斥: {src:?}"
            );

            // 属性 3：项目搜索正则真实产出的命中列，至少有一处被 Filter::definitions 确认。
            let hits: Vec<(usize, usize)> = src
                .lines()
                .enumerate()
                .flat_map(|(li, raw)| {
                    search_re
                        .find_iter(raw)
                        .map(move |m| (li, raw[..m.start()].chars().count()))
                })
                .collect();
            let confirmed = filter.definitions(ts, &rope, &hits);
            assert!(
                confirmed.iter().any(|&ok| ok),
                "真实搜索命中须被确认: {src:?} hits={hits:?}"
            );
        }
    }

    // 属性 4：导入列表内部插入含 `}` 的单行/多行注释，不得提前结束列表导致误判为定义。
    let list_noises = [
        "  // }\n",
        "  /* } */\n",
        "  /*\n  }\n  */\n",
        "  /* } from './fake'; */\n",
    ];
    for noise in list_noises {
        let src = format!("import {{\n{noise}  type Target,\n}} from './x';\n");
        let rope = Rope::from_str(&src);
        assert!(
            finder.in_text(&rope, ts).is_empty(),
            "导入列表内注释不应导致误判: {src:?}"
        );
    }

    // 属性 5：嵌套在 `[]` / `()` / `<>` 内的禁词（typeof/import/use）不影响外层合法声明。
    let attr_cases = [
        ("A.cs", "[Attr(typeof(X))] class Target {}\n"),
        ("A.cs", "[Attr(import(X))] public class Target {}\n"),
        (
            "a.cpp",
            "template<typename T> requires Concept<T> class Target {}\n",
        ),
        (
            "a.rs",
            "struct Foo<'a> { pub fn Target(&'a self) -> u8 { 0 } }\n",
        ),
    ];
    for (file, src) in attr_cases {
        let lang = winc_syntax::detect(file);
        let rope = Rope::from_str(src);
        assert_eq!(
            finder.in_text(&rope, lang).len(),
            1,
            "闭合属性/泛型/生命周期不应误杀声明: {src:?}"
        );
    }

    // 超过 300 行的长块注释（含反引号）结束后，真实定义仍可在 `in_text` 与 `definition_at` 命中。
    let long_comment = format!(
        "/*\n{}const s = `\n*/\ntype Target = string;\n",
        "padding\n".repeat(300)
    );
    let long_rope = Rope::from_str(&long_comment);
    assert_eq!(finder.in_text(&long_rope, ts).len(), 1);
    assert!(
        finder
            .definition_at(&long_rope, 303, "type Target = string;\n", ts)
            .is_some()
    );
}
