//! 为从文件夹安装的智能体插件构建本机辅助程序。
use std::{env, fs, process::Command};

pub(super) fn build() -> Result<bool, String> {
    let root = super::root();
    let plugin = root.join("plugins/winc-agents");
    let output = plugin.join(".winc-bin");
    let target = root.join("target");
    let status = Command::new(env!("CARGO"))
        .current_dir(&root)
        .args([
            "build",
            "--locked",
            "-p",
            "winc-agent",
            "--bin",
            "winc-agent",
            "--target-dir",
        ])
        .arg(&target)
        .status()
        .map_err(|err| err.to_string())?;
    if !status.success() {
        return Ok(false);
    }
    let name = format!("winc-agent{}", env::consts::EXE_SUFFIX);
    fs::create_dir_all(&output)
        .and_then(|()| fs::copy(target.join("debug").join(&name), output.join(&name)))
        .map_err(|err| err.to_string())?;
    println!("从文件夹安装插件 → {}", plugin.display());
    Ok(true)
}
