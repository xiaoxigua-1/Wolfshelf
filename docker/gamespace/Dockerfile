# syntax=docker/dockerfile:1.4
ARG BASE_APP_IMAGE=ghcr.io/games-on-whales/base-app:fedora

# hadolint ignore=DL3006
FROM ${BASE_APP_IMAGE}

RUN dnf install -y --nogpgcheck --repofrompath 'terra,https://repos.fyralabs.com/terra$releasever' terra-release terra-gpg-keys
RUN dnf install -y umu-launcher /usr/bin/getopt \
    mesa-vulkan-drivers.i686 && \
    dnf clean all

RUN chown -R 1000:1000 ${HOME}

COPY --chmod=777 docker/gamespace/scripts/startup.sh /opt/gow/startup-app.sh
COPY docker/gamespace/overlay /

ENV TARGET_EXE=example.exe
# Let umu-launcher resolve (and download on first run) the UMU-Proton build.
ENV PROTONPATH=UMU-Proton
