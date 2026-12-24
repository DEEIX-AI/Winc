#!/usr/bin/env bash
# Native, unsigned x86_64 build for an EL8 user account. Only --prepare uses the network.
set -euo pipefail
cd "$(dirname "$0")/../.."
target=x86_64-unknown-linux-gnu
source release/linux/baseline.env
if [[ $(uname -m) != x86_64 || $(getconf GNU_LIBC_VERSION) != "glibc $GLIBC_FLOOR" ]]; then
  echo "Build on x86_64 with glibc $GLIBC_FLOOR (e.g. Rocky Linux 8.10)." >&2
  exit 1
fi
case "${1:-}" in
  --prepare)
    cargo fetch --locked --target "$target"
    node release/linux/download-tools.mjs
    exit 0
    ;;
  '') ;;
  *) echo "usage: bash release/linux/appimage-el8.sh [--prepare]" >&2; exit 2 ;;
esac

export CARGO_NET_OFFLINE=true
unset WINC_UPDATE_CHANNELS WINC_UPDATE_PUBLIC_KEY WINC_REMOTE_SERVERS
node release/linux/download-tools.mjs --offline
release="target/$target/release"
cargo build --release --locked --target "$target" -p winc -p winc-pty
cargo run --locked -p xtask -- icons "$release/bundle/icons"
bash release/linux/verify-baseline.sh "$release/winc" "$release/winc-pty"
bash release/linux/package.sh "$target" --appimage-only

version=$(node release/common/version.mjs)
image="$PWD/$release/bundle/appimage/Winc-$version-linux-x64.AppImage"
workdir=$(mktemp -d)
trap 'rm -rf -- "$workdir"' EXIT
(cd "$workdir" && "$image" --appimage-extract >/dev/null)
app="$workdir/squashfs-root"
test -x "$app/usr/bin/winc-pty"
test -d "$app/usr/lib"
test ! -e "$app/usr/lib/winc"
if [[ -n $(find "$app/usr/lib" -name 'libwayland*' -print -quit) ]]; then
  echo "Unexpected Wayland library in AppImage" >&2
  exit 1
fi
bash release/linux/verify-baseline.sh "$app/usr/bin/winc" "$app/usr/bin/winc-pty"
test "$("$app/AppRun" --version)" = "winc $version"
echo "$image"
