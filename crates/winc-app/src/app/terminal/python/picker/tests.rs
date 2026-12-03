//! 解释器列表的名字：版本号加上环境的名字。

use super::*;

#[test]
fn rows_are_named_by_version_and_environment() {
    let folder = PathBuf::from("/code/app");
    let list = PythonList {
        folders: vec![folder.clone()],
        ..Default::default()
    };
    let interpreter = |python: &str, env: Env, version: Option<&str>| Interpreter {
        python: PathBuf::from(python),
        env,
        version: version.map(str::to_owned),
    };
    let cases = [
        (
            interpreter(
                "/code/app/api/.venv/bin/python",
                Env::Venv(folder.join("api/.venv")),
                Some("3.12.1"),
            ),
            "Python 3.12.1 (api/.venv)",
            "api/.venv/bin/python",
        ),
        (
            interpreter(
                "/opt/conda/bin/python",
                Env::Conda("/opt/conda".into()),
                Some("3.10.2"),
            ),
            "Python 3.10.2 (conda: base)",
            "/opt/conda/bin/python",
        ),
        (
            interpreter(
                "/opt/conda/envs/ml/bin/python",
                Env::Conda("/opt/conda/envs/ml".into()),
                None,
            ),
            "Python (conda: ml)",
            "/opt/conda/envs/ml/bin/python",
        ),
        (
            interpreter("/usr/bin/python3", Env::System, Some("3.9")),
            "Python 3.9",
            "/usr/bin/python3",
        ),
    ];
    for (interpreter, title, detail) in cases {
        let row = PythonRow::Interpreter(&interpreter);
        assert_eq!(list.title(row), title);
        assert_eq!(list.detail(row), detail);
    }
}
