#!/bin/bash
set -e

source /opt/gow/launch-comp.sh

target_dir=$(dirname "$TARGET_EXE")
target_name=$(basename "$TARGET_EXE")
game_home="/home/${UNAME}/game"

case "$target_dir" in
  # The game was seeded into the private copy by 11-seed-game-home.sh.
  /*) cd "$game_home" ;;
  *) cd "$target_dir" ;;
esac

launcher umu-run "$target_name"
