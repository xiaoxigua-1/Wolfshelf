#!/bin/bash

# Give the runtime user ownership of the gamescope binary so the unprivileged
# process can initialize and create its runtime files.
set -e

GAMESCOPE_BIN=$(command -v gamescope || true)
if [ -n "$GAMESCOPE_BIN" ]; then
  chown "${UNAME}":"${UNAME}" "$GAMESCOPE_BIN"
fi
