# syntax=docker/dockerfile:1.4
ARG BASE_APP_IMAGE=ghcr.io/games-on-whales/base-app:fedora

# hadolint ignore=DL3006
FROM ${BASE_APP_IMAGE}

RUN dnf install -y --nogpgcheck --repofrompath 'terra,https://repos.fyralabs.com/terra$releasever' terra-release terra-gpg-keys
RUN dnf install -y umu-launcher /usr/bin/getopt \
    mesa-libGL.i686 mesa-libEGL.i686 \
    vulkan-loader vulkan-loader.i686 \
    mesa-libGL.i686 mesa-libEGL.i686 \
    alsa-plugins-pulseaudio.i686 dbus-libs.i686 freetype.i686 \
    mesa-vulkan-drivers mesa-vulkan-drivers.i686 && \
    dnf clean all

RUN chown -R 1000:1000 ${HOME}

COPY --chmod=777 docker/gamespace/scripts/startup.sh /opt/gow/startup-app.sh
COPY docker/gamespace/overlay /

ENV TARGET_EXE=example.exe
# Let umu-launcher resolve (and download on first run) the GE-Proton build.
ENV PROTONPATH=GE-Proton
# Run the game inside gamescope so Wine's internal desktop window collapses
# into one fullscreen surface instead of showing up as an extra stream window.
ENV RUN_GAMESCOPE=1
