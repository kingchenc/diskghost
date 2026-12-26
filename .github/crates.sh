#!/usr/bin/env bash
# The three packages for crates.io.
#
#   crates.sh check          look them over and build each from its package alone
#   crates.sh publish <tag>  publish those that crates.io does not have yet
#
# A published version can never be changed or taken back. So `check` comes first,
# and `publish` passes over what is there already: it can be run again.
set -euo pipefail
cd "$(dirname "$0")/.."

app=gui/src-tauri/Cargo.toml
version_of() { cargo metadata --no-deps --format-version 1 --manifest-path "$1" | jq -r '.packages[0].version'; }
version=$(version_of Cargo.toml)
if [ "$(version_of $app)" != "$version" ]; then
  echo "the app is $(version_of $app), the rest $version" >&2
  exit 1
fi

# Whether crates.io has this version of a package. Any answer but yes or no ends
# the script: it is not taken for a no.
published() {
  local answer
  answer=$(curl -sS --retry 3 -w '\n%{http_code}' "https://index.crates.io/di/sk/$1")
  case ${answer##*$'\n'} in
    200) grep -q "\"vers\":\"$version\"" <<<"$answer" ;;
    404) return 1 ;;
    *) echo "crates.io's index: $answer" >&2; exit 1 ;;
  esac
}

case ${1:-} in
  check)
    # The app needs the engine at a version that is not published yet.
    here="patch.crates-io.diskghost-core.path=\"$PWD/crates/diskghost-core\""
    if command -v cygpath >/dev/null; then here="patch.crates-io.diskghost-core.path=\"$(cygpath -m "$PWD")/crates/diskghost-core\""; fi
    cargo package --list -p diskghost-core
    cargo package --list -p diskghost
    cargo package --list --manifest-path $app
    cargo publish --dry-run --workspace
    cargo publish --dry-run --manifest-path $app --config "$here"
    ;;
  publish)
    if [ "${2:-}" != "v$version" ]; then
      echo "the tag is '${2:-}', the packages are $version" >&2
      exit 1
    fi
    # The engine first: the two others need it there.
    for name in diskghost-core diskghost diskghost-gui; do
      if published $name; then
        echo "$name $version is there already"
        continue
      fi
      manifest=Cargo.toml
      if [ $name = diskghost-gui ]; then manifest=$app; fi
      # Built from its package by `check` before; not again beside the key.
      cargo publish --no-verify --manifest-path $manifest -p $name
    done
    ;;
  *)
    echo "usage: crates.sh check | publish <tag>" >&2
    exit 2
    ;;
esac
