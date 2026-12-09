#!/usr/bin/env bash

# umu and Steam data are bind mounts shared by every game container; make sure
# they exist and belong to the runtime user, who writes downloads into them.
set -e

home="/home/${UNAME}"
data_dir="${home}/.local/share"

mkdir -p "${data_dir}/umu" "${data_dir}/Steam"
chown -R "${UNAME}:${UNAME}" "${data_dir}/umu" "${data_dir}/Steam"
chown "${UNAME}:${UNAME}" "${home}/.local" "${data_dir}"
