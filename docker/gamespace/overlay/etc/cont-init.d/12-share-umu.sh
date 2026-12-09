#!/usr/bin/env bash

# umu data is a bind mount shared by every game container; make sure it exists
# and belongs to the runtime user, who downloads Proton builds into it.
set -e

home="/home/${UNAME}"
umu_dir="${home}/.local/share/umu"

mkdir -p "${umu_dir}"
chown -R "${UNAME}:${UNAME}" "${umu_dir}"
chown "${UNAME}:${UNAME}" "${home}/.local" "${home}/.local/share"
