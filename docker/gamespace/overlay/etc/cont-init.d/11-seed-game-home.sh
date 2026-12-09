#!/usr/bin/env bash

# Seed the profile's private copy of the game before the launcher drops to the
# runtime user, then hand it over so Wine/umu can read and write it.
set -e

target_dir=$(dirname "${TARGET_EXE}")
game_home="/home/${UNAME}/game"

case "${target_dir}" in
  /*)
    # Seed on the first run only; later runs reuse the private copy as-is.
    mkdir -p "${game_home}"
    if [ -z "$(ls -A "${game_home}" 2>/dev/null)" ]; then
      gow_log "Seeding ${game_home} from ${target_dir}"
      cp -a "${target_dir}/." "${game_home}/"
    fi
    chown -R "${UNAME}:${UNAME}" "${game_home}"
    ;;
esac
