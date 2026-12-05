#!/usr/bin/env bash

# Wolf bind-mounts the host game library at /games. Make it group-writable and
# add the runtime user to the root group so games and Wine/umu subprocesses can
# create saves, logs and Proton prefixes without UID mismatches.
set -e

shopt -s dotglob nullglob

chmod g+rw -R /games
usermod -aG root "${UNAME}"

shopt -u dotglob nullglob
