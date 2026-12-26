#!/usr/bin/env bash
# Puts a finished program into the job's PATH, one that would take minutes to build:
#
#   tool.sh cargo-tauri | cargo-deny
#
# It is fetched from its own release and must have the checksum below. For a newer version
# its lines are changed: the version, and what the release says of its files.
set -euo pipefail

case "$1" in
  cargo-tauri) from=tauri-apps/tauri/releases/download/tauri-cli-v2.13.1 ;;
  cargo-deny) from=EmbarkStudios/cargo-deny/releases/download/0.22.3 ;;
esac
case "$1 $RUNNER_OS $RUNNER_ARCH" in
  "cargo-tauri Linux X64")
    file=cargo-tauri-x86_64-unknown-linux-gnu.tgz
    sum=a7ce5f42f83c7c6d943b64497969a36d496ca7a10f5be1c4e231e4c29684a245 ;;
  "cargo-tauri Windows X64")
    file=cargo-tauri-x86_64-pc-windows-msvc.zip
    sum=b4ecddd30c3150e0c9ca829a2b65d8c56e03adfb94bb9bb2437cafb2c0b32f3c ;;
  "cargo-tauri macOS ARM64")
    file=cargo-tauri-aarch64-apple-darwin.zip
    sum=226c0e0983c7f94df459997f673a8a118c63771b0175f6acf5a21b9307f2f468 ;;
  "cargo-deny Linux X64")
    file=cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz
    sum=f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c ;;
  *)
    echo "no finished $1 is known here for $RUNNER_OS $RUNNER_ARCH" >&2
    exit 1 ;;
esac

to=$RUNNER_TEMP/tools
mkdir -p "$to"
cd "$to"
curl -sSfL --retry 5 --retry-all-errors -o "$file" "https://github.com/$from/$file"
if command -v sha256sum >/dev/null; then have=$(sha256sum <"$file"); else have=$(shasum -a 256 <"$file"); fi
if [ "${have%% *}" != "$sum" ]; then
  echo "$file has the checksum ${have%% *}, not $sum" >&2
  exit 1
fi
case $file in
  # The Bash of the Windows machines has no unzip; Windows' own tar reads both.
  *.zip) if [ "$RUNNER_OS" = Windows ]; then "$SYSTEMROOT/System32/tar.exe" -xf "$file"; else unzip -qo "$file"; fi ;;
  *) tar -xzf "$file" ;;
esac
rm "$file"
program=$(find . -type f \( -name "$1" -o -name "$1.exe" \) -print -quit)
"$program" --version
folder=$(cd "$(dirname "$program")" && pwd)
if command -v cygpath >/dev/null; then folder=$(cygpath -w "$folder"); fi
echo "$folder" >>"$GITHUB_PATH"
