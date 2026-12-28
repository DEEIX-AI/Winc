//! Winc 智能体插件的本机辅助进程。
fn main() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
        // 看护进程：只守着 agent，不进事件循环。
        if args.get(1).is_some_and(|arg| arg == "supervise") {
            let parent = args
                .get(2)
                .map_or_else(String::new, |arg| arg.to_string_lossy().into_owned());
            std::process::exit(winc_agent::supervise::run(
                &parent,
                args.get(3..).unwrap_or(&[]),
            ));
        }
    }
    winc_agent::host::run()
}
