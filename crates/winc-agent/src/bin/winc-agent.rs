//! Winc 智能体插件的本机辅助进程。
fn main() -> std::io::Result<()> {
    winc_agent::host::run()
}
