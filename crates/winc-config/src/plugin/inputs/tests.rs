use super::super::Plugin;
use super::super::authoring::check;
use super::*;

const MANIFEST: &str = r#"{
  "id": "acme.run", "name": "Run", "version": "1.0.0", "winc": ">=0.2.0",
  "contributes": {
    "inputs": [
      {"key": "entry", "title": "Entry", "type": "file", "extensions": ["py"],
       "default": ["main.py", "src/*/__main__.py"]},
      {"key": "out", "title": "Out", "type": "folder", "default": ["build"]},
      {"key": "save", "title": "Save", "type": "saveFile", "default": ["out.txt"]},
      {"key": "name", "title": "Name", "type": "text", "default": ["app"]},
      {"key": "empty", "title": "Empty", "type": "file", "default": []},
      {"key": "many", "title": "Many", "type": "folder", "default": MANY},
      {"key": "rooted", "title": "Rooted", "type": "file", "default": ["/main.py"]},
      {"key": "parent", "title": "Parent", "type": "file", "default": ["src/../main.py"]},
      {"key": "variable", "title": "Variable", "type": "file", "default": ["${x}/main.py"]},
      {"key": "home", "title": "Home", "type": "folder", "default": ["~/work"]},
      {"key": "deep", "title": "Deep", "type": "folder", "default": ["a/b/c/d/e/f/g/h/i"]},
      {"key": "number", "title": "Number", "type": "file", "default": ["main.py", 1]}
    ]
  }
}"#;

fn manifest() -> String {
    let many: Vec<String> = (0..=MAX_DEFAULT_CANDIDATES)
        .map(|index| format!("\"dir{index}\""))
        .collect();
    MANIFEST.replace("MANY", &format!("[{}]", many.join(", ")))
}

#[test]
fn candidate_defaults_are_limited_to_file_and_folder_with_project_file_paths() {
    let text = manifest();
    let plugin = Plugin::parse(&text, "0.2.441").unwrap();
    let keys: Vec<&str> = plugin
        .inputs
        .iter()
        .map(|input| input.key.as_str())
        .collect();
    assert_eq!(keys, ["entry", "out"]);
    let candidates: Vec<&str> = plugin.inputs[0].default_candidates().collect();
    assert_eq!(candidates, ["main.py", "src/*/__main__.py"]);
    assert_eq!(
        plugin.inputs[0].resolve_default(|_| None, str::to_owned),
        None
    );

    let invalid = |index| {
        t!(
            "config-plugin-invalid-entry",
            field = "inputs",
            index = index
        )
    };
    let path =
        |index, text: &str| candidate_path_message("inputs", index, &Json::String(text.into()));
    let expected = [
        invalid(3),
        invalid(4),
        candidate_count_message("inputs", 5),
        candidate_count_message("inputs", 6),
        path(7, "/main.py"),
        path(8, "src/../main.py"),
        path(9, "${x}/main.py"),
        path(10, "~/work"),
        path(11, "a/b/c/d/e/f/g/h/i"),
        candidate_path_message("inputs", 12, &Json::Number(1.0)),
    ];
    assert_eq!(plugin.problems, expected);

    // 编辑器中的诊断落在无效的候选路径上。
    let problems = check(&text, "0.2.441");
    let rooted = problems
        .iter()
        .find(|problem| problem.message == expected[4])
        .unwrap();
    let line = text.lines().nth(rooted.start.line).unwrap();
    let column = line
        .chars()
        .take(rooted.start.column)
        .collect::<String>()
        .len();
    assert!(line[column..].starts_with("\"/main.py\""));
}
