#!/bin/bash
set -e

source /opt/gow/launch-comp.sh

# Launch the chosen executable through umu-run from its own directory so the
# game's relative data paths resolve correctly.
target_dir=$(dirname "$TARGET_EXE")
target_name=$(basename "$TARGET_EXE")

cd "$target_dir"

launcher umu-run "$target_name"
