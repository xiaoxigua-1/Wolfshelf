#!/bin/bash
set -e

source /opt/gow/bash-lib/utils.sh

# Keep the launcher() interface so startup-app.sh stays simple:
#   source /opt/gow/launch-comp.sh
#   launcher wolfshelf-app
#
# This does not start gamescope / sway; the app connects directly to the
# Wayland compositor provided by Wolf and provides its own D-Bus session.
function launcher() {
  gow_log "[exec] Starting: $*"
  exec dbus-run-session -- "$@"
}
