#!/usr/bin/env bash

set -e

gow_log "**** Configure default game folder ****"

if [[ "${UNAME}" != "root" ]]; then
  PUID="${PUID:-1000}"
  PGID="${PGID:-1000}"

  gow_log "Ensure game directory is writable"
  chown -R "${PUID}:${PGID}" /games
else
  gow_log "Container running as root. Nothing to do."
fi

gow_log "DONE"
