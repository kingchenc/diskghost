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
sudo apt-get update
sudo apt-get install -y "$@"
