#!/usr/bin/env bash
# Installs packages on GitHub's Linux machines: those named, or what the app needs to be
# built. They are fetched each time: that takes three seconds, a cache of them no less, and
# most of the rest is unpacking them.
set -euo pipefail

if [ $# = 0 ]; then
  set -- libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libgtk-3-dev
fi
# The machine is thrown away after the job: no need to wait for the disk at every file.
echo force-unsafe-io | sudo tee /etc/dpkg/dpkg.cfg.d/unsafe-io >/dev/null

# The lists and the packages, within so many seconds each.
fetch() {
  local most=$1; shift
  sudo timeout -k 5 "$most" apt-get update &&
    sudo timeout -k 5 "$most" apt-get install -y --download-only "$@"
}
# The server beside GitHub's machines gave a hundred kilobytes a second on one day, and the
# job's time was used up. Then the packages come from Ubuntu's own, and what is there already
# stays.
if ! fetch "${PATIENCE:-90}" "$@"; then
  echo "::notice::The nearest package server is too slow or does not answer: Ubuntu's own is asked now."
  # azure.archive.ubuntu.com, or the one of another host; where no list names such a one,
  # the same are asked once more.
  near='[a-z0-9.-]+\.archive\.ubuntu\.com'
  { sudo grep -rlE "$near" /etc/apt || true; } | sudo xargs -r sed -i -E "s#$near#archive.ubuntu.com#g"
  fetch 300 "$@"
fi
sudo apt-get install -y "$@"
