#!/bin/bash

# Run the app inside gamescope at the requested virtual resolution, then start
# the portal services it needs for file dialogs before exec'ing the app.
exec gamescope ${GAMESCOPE_MODE} -W "${GAMESCOPE_WIDTH}" -H "${GAMESCOPE_HEIGHT}" -r "${GAMESCOPE_REFRESH}" -- sh -c '
  dbus-update-activation-environment \
    WAYLAND_DISPLAY DISPLAY XDG_SESSION_TYPE XDG_CURRENT_DESKTOP
  /usr/libexec/xdg-desktop-portal-gtk &
  /usr/libexec/xdg-desktop-portal &
  sleep 1
  exec "$@"
' sh "$@"
