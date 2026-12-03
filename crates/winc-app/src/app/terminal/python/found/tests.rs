//! 查找 Python 解释器：各处的环境按目录布局识别，版本号取自环境的记录或目录名。

use super::*;

/// 在 `root` 下建出 `files` 中的各个文件（内容为空，`pyvenv.cfg` 按给定内容）。
fn build(root: &Path, files: &[(&str, &str)]) {
    for (file, text) in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

#[test]
fn interpreters_are_listed_by_place() {
    let dir = tempfile::tempdir().unwrap();
    let (project, home, bin) = (
        dir.path().join("p"),
        dir.path().join("h"),
        dir.path().join("b"),
    );
    let conda = home.join("miniconda3");
    let environments = format!("{}\n", conda.display());
    build(
        &project,
        &[
            (
                ".venv/pyvenv.cfg",
                "home = /usr/bin\nversion_info = 3.12.1.final.0\n",
            ),
            (".venv/bin/python", ""),
            ("api/venv/pyvenv.cfg", "version = 3.11.4\n"),
            ("api/venv/bin/python", ""),
            ("docs/readme.md", ""),
        ],
    );
    build(
        &home,
        &[
            (".conda/environments.txt", &environments),
            ("miniconda3/conda-meta/python-3.10.2-h1_0.json", ""),
            ("miniconda3/conda-meta/python-dateutil-2.8.2-pyhd.json", ""),
            ("miniconda3/bin/python", ""),
            ("miniconda3/envs/ml/conda-meta/python-3.9.7-h2_0.json", ""),
            ("miniconda3/envs/ml/bin/python", ""),
            (".pyenv/versions/3.9.0/bin/python", ""),
            (".pyenv/versions/3.13.0/bin/python", ""),
        ],
    );
    build(&bin, &[("python3", "")]);
    let folders = [project.clone()];
    let places = Places {
        folders: &folders,
        home: Some(&home),
        path: Some(bin.as_os_str()),
        windows: false,
    };
    let listed: Vec<(PathBuf, Option<PathBuf>, Option<String>)> = (interpreters(&places)
        .into_iter())
    .map(|i| (i.python, i.env.root().map(Path::to_path_buf), i.version))
    .collect();
    let row = |python: PathBuf, root: Option<PathBuf>, version: &str| {
        (python, root, Some(version.to_owned()))
    };
    let pyenv = home.join(".pyenv/versions");
    assert_eq!(
        listed,
        [
            row(
                project.join(".venv/bin/python"),
                Some(project.join(".venv")),
                "3.12.1"
            ),
            row(
                project.join("api/venv/bin/python"),
                Some(project.join("api/venv")),
                "3.11.4"
            ),
            row(conda.join("bin/python"), Some(conda.clone()), "3.10.2"),
            row(
                conda.join("envs/ml/bin/python"),
                Some(conda.join("envs/ml")),
                "3.9.7"
            ),
            row(pyenv.join("3.13.0/bin/python"), None, "3.13.0"),
            row(pyenv.join("3.9.0/bin/python"), None, "3.9.0"),
            (bin.join("python3"), None, None),
        ]
    );
}

#[test]
fn environments_are_told_apart_by_layout() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    build(
        root,
        &[
            ("venv/pyvenv.cfg", ""),
            ("venv/Scripts/python.exe", ""),
            ("conda/conda-meta/history", ""),
            ("conda/python.exe", ""),
            ("Python312/python.exe", ""),
        ],
    );
    let cases = [
        (
            "venv/Scripts/python.exe",
            Env::Venv(root.join("venv")),
            None,
        ),
        ("conda/python.exe", Env::Conda(root.join("conda")), None),
        ("Python312/python.exe", Env::System, Some("3.12")),
    ];
    for (python, env, version) in cases {
        let found = describe(&root.join(python), true);
        assert_eq!(found.env, env, "{python}");
        assert_eq!(found.version.as_deref(), version, "{python}");
    }
}

#[test]
fn version_numbers_keep_the_leading_digits() {
    let cases = [
        ("3.12.1.final.0", Some("3.12.1")),
        ("3.12", Some("3.12")),
        ("3", None),
        ("latest", None),
        ("3.13.0rc1", Some("3.13")),
    ];
    for (text, expected) in cases {
        assert_eq!(numeric(text).as_deref(), expected, "{text}");
    }
}
