# Winc Vim 修改版

本分支在 [DEEIX-AI/Winc 的 dev 提交 77b28579](https://github.com/DEEIX-AI/Winc/commit/77b28579f404228d8226922c96af5f1206ed66dd) 上开发。在设置中的“关于”页可看到 MaNan93 Fork 标识。原项目的版权和许可证见 [NOTICE](NOTICE) 和 [LICENSE](LICENSE)。

## Vim 操作

在设置中开启 Vim 模式，按 `Esc` 进入普通模式。

| 操作 | 效果 |
| --- | --- |
| `gf` | 打开光标处文件，也可把光标放在 `-f` 或 `-F` 上。 |
| `-f child.f` | 子清单继承当前解析目录。 |
| `-F dir/child.f` | 先按当前基准找到子清单，再用子清单所在目录解析其内容。 |
| `+incdir+dir1+dir2` | 在目录名上按 `gf` 在文件树中定位目录。 |
| `Ctrl+o` / `Ctrl+i` | 后退或前进，并恢复跳转时的解析目录。 |
| `Shift` + 左键 | 使用 Vim `*` 搜索光标下的完整单词，`n` 继续，`N` 反向。 |

直接打开的 `.f`、`.fl`、`.flist`、`.filelist` 和 `.lst` 从所在目录开始解析。支持绝对路径、`~/`、`$VAR` 和 `${VAR}`。启动 Winc 之前导出变量。不执行 shell 命令，不解析带空格的路径和宏表达式。

## Rocky Linux 8.10 x86_64

维护目标为 glibc 2.28、XFCE/X11、普通用户和离线使用。构建机需要仓库指定的 Rust 工具链、C 编译器、binutils、Node.js、desktop-file-validate 和可执行的临时目录。使用同一架构和系统基线，在联网构建机上预取 Cargo 依赖与上游固定版本的打包工具。

```bash
bash release/linux/appimage-el8.sh --prepare
```

离线构建需要预装相同工具链、Cargo 缓存和配置，以及仓库内的 `target/release-tools/`。保留这些文件后运行以下命令。

```bash
CARGO_NET_OFFLINE=true cargo test -p winc-app --lib vim::
bash release/linux/appimage-el8.sh
```

产物位于 `target/x86_64-unknown-linux-gnu/release/bundle/appimage/`。脚本复用官方打包流程、图标、桌面入口、AppRun 与基线校验。包内包含 `winc` 和 `winc-pty`，无需安装 deb、启动 Docker 或使用 root。目标机需要已有 X11、字体和相关桌面运行库。离线使用本地编辑功能无需下载更新或远端服务器。

没有 FUSE 时，在用户可写且允许执行程序的目录中运行以下命令。可将提取后的 `squashfs-root` 整体移到用户目录，保留其中的相对路径。

```bash
chmod +x Winc-*-linux-x64.AppImage
./Winc-*-linux-x64.AppImage --appimage-extract
./squashfs-root/AppRun --version
./squashfs-root/AppRun
```

## Windows x64 安装程序

使用 [官方 Windows 构建流程](.github/workflows/release-windows.yml) 中的主程序、终端助手、图标和 ConPTY 组件。将同一提交编译的 Linux x86_64 服务程序放到 `target/remote-server/winc-server-Linux-x86_64`，供本地 WSL 使用。仅生成本地未签名 NSIS 安装程序时，在 PowerShell 7 中执行以下命令。需要 Node.js 和 NSIS。

```powershell
$target = 'x86_64-pc-windows-msvc'
cargo build --release --locked --target $target -p winc -p winc-pty
cargo xtask icons "target/$target/release/bundle/icons"
./release/windows/conpty.ps1 -Destination "target/$target/release" -Target $target
./release/windows/package.ps1 -Phase nsis -Target $target
```

也可用 MinGW 在 Linux 上交叉编译。准备 Rust 的 `x86_64-pc-windows-gnu` 目标和 x86_64 MinGW-w64 工具链后执行以下命令。

```bash
win=x86_64-pc-windows-gnu
linux=x86_64-unknown-linux-gnu
cargo build --release --locked --target "$linux" -p winc-server
install -Dm755 "target/$linux/release/winc-server" target/remote-server/winc-server-Linux-x86_64
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=8 CARGO_PROFILE_RELEASE_LTO=thin CARGO_BUILD_JOBS=3
cargo build --release --locked --target "$win" -p winc-pty
echo '1 ICON "crates/winc-app/assets/winc.ico"' | x86_64-w64-mingw32-windres -J rc -O coff -o target/winc-icon.o
cargo rustc --release --locked --target "$win" -p winc --bin winc -- -C link-arg="$PWD/target/winc-icon.o"
cargo xtask icons "target/$win/release/bundle/icons"
```

在 Windows 工作目录保留相同路径的程序、图标和 WSL 服务文件。ConPTY 使用 x64 组件，NSIS 读取 GNU 目标目录。

```powershell
./release/windows/conpty.ps1 -Destination target/x86_64-pc-windows-gnu/release -Target x86_64-pc-windows-msvc
./release/windows/package.ps1 -Phase nsis -Target x86_64-pc-windows-gnu
```

安装包位于目标的 `release/bundle/nsis/` 下。安装程序沿用 Winc 的当前用户安装目录、配置和文件关联，安装前请退出正在运行的 Winc。
