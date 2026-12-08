#!/bin/bash
set -e

source /opt/gow/launch-comp.sh

target_dir=$(dirname "$TARGET_EXE")
target_name=$(basename "$TARGET_EXE")
# Wolf mounts the profile's persistent state at the user's home, so this copy
# survives restarts and belongs to one profile only.
game_home="/home/${UNAME}/game"

case "$target_dir" in
  /*)
    # Seed the private copy on the first run; later runs reuse it as-is.
    if [ -z "$(ls -A "$game_home" 2>/dev/null)" ]; then
      echo "Seeding ${game_home} from ${target_dir}"
      mkdir -p "$game_home"
      cp -a "${target_dir}/." "${game_home}/"
    fi
    cd "$game_home"
    ;;
  *)
    # Relative (or empty) target: nothing to seed, keep the original behaviour.
    cd "$target_dir"
    ;;
esac

launcher umu-run "$target_name"
