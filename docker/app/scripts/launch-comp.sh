#!/bin/bash
set -e

source /opt/gow/bash-lib/utils.sh

# Keep the launcher() interface so startup-app.sh stays simple:
#   source /opt/gow/launch-comp.sh
#   launcher wolfshelf
#
# This does not start gamescope / sway; the app connects directly to the
# Wayland compositor provided by Wolf. It only provides a D-Bus session and
# xdg-desktop-portal (for the file picker).
function launcher() {
  gow_log "[exec] Starting: $*"

  exec dbus-run-session -- bash -c '
    dbus-update-activation-environment \
    WAYLAND_DISPLAY DISPLAY XDG_SESSION_TYPE XDG_CURRENT_DESKTOP
    /usr/libexec/xdg-desktop-portal-gtk &
    /usr/libexec/xdg-desktop-portal &
    exec "$@"
  ' bash "$@"
}
