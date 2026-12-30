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
    // 避免原地改写正在使用的可执行文件。macOS 可能沿用旧文件的签名缓存并终止新进程。
    fs::create_dir_all(&output).map_err(|err| err.to_string())?;
    let staged = output.join(format!(".{name}.{}.tmp", std::process::id()));
    let destination = output.join(&name);
    fs::copy(target.join("debug").join(&name), &staged)
        .and_then(|_| fs::rename(&staged, &destination))
        .inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
        .map_err(|err| format!("{}: {err}", destination.display()))?;
    println!("从文件夹安装插件 → {}", plugin.display());
    Ok(true)
}
