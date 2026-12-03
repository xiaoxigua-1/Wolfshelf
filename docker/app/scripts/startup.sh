#!/bin/bash
set -e

source /opt/gow/bash-lib/utils.sh

# Pure Wayland; no X server is needed (the original wait-x11 block is removed).
exec /opt/gow/startup-app.sh
