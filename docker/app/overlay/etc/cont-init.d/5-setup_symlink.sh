#!/usr/bin/env bash

# Wolf mounts the app's persistent state at /home/retro while some tools still
# expect their home at /root. Move the root home into retro's home and symlink
# /root so both paths resolve to the same writable, persisted directory.
set -e

shopt -s dotglob nullglob

mv -n /root/* /home/retro/
rm -rf /root
ln -s /home/retro/ /root

# Seed the app config directory (e.g. the GTK settings shipped in the image).
mkdir -p /root/.config
mv -n /opt/gow/config/* /root/.config

shopt -u dotglob nullglob
