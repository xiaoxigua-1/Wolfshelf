#!/bin/bash
set -e

source /opt/gow/launch-comp.sh

cd $(dirname $TARGET_EXE)

launcher umu-run $(basename $TARGET_EXE)
