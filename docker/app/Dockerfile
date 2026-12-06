# syntax=docker/dockerfile:1
#
# Multi-stage build for the Wolfshelf GUI.
#
# Build with the repository root as the build context so the workspace sources
# are available:
#
#   docker build -f docker/app/Dockerfile -t wolfshelf-app .
#
ARG BASE_IMAGE=ghcr.io/games-on-whales/base:edge

#################################
# Build stage: compile the GUI app (crates/app)
#################################
# The builder uses the same base image as the runtime so the resulting binary
# links against the exact same libraries that are present at runtime.
FROM ${BASE_IMAGE} AS builder
USER root

ENV DEBIAN_FRONTEND=noninteractive

# Toolchain and headers needed to compile the Rust workspace.
RUN apt-get update -y && \
    apt-get install -y --no-install-recommends \
        build-essential pkg-config cmake perl python3 clang libclang-dev \
        curl ca-certificates git \
        libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
        libxcb1-dev libx11-dev \
        libfontconfig1-dev libdbus-1-dev libvulkan-dev \
    && rm -rf /var/lib/apt/lists/*

# Install the Rust toolchain into fixed locations so it is on PATH regardless
# of the base image's HOME.
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH="/usr/local/cargo/bin:${PATH}"
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --profile minimal --no-modify-path

WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p wolfshelf-client -p wolfshelf-admin

#################################
# Runtime stage
#################################
FROM ${BASE_IMAGE}

ENV DEBIAN_FRONTEND=noninteractive

#################################
# Package overview
#################################
# Graphics (GPUI uses Vulkan and native Wayland):
#   mesa-vulkan-drivers libvulkan1 libgbm1 libegl1 libgles2 libgl1-mesa-dri
# NVIDIA (only needed for NVIDIA GPUs; AMD/Intel can drop this line):
#   libnvidia-egl-wayland1 libnvidia-egl-gbm1
# GPUI runtime libraries:
#   libxkbcommon0 libwayland-client0 libfontconfig1 fontconfig
# Fonts (CJK):
#   fonts-noto-cjk
# File picker (xdg-desktop-portal):
#   xdg-desktop-portal xdg-desktop-portal-gtk
#   dbus dbus-user-session              -> the portal needs a D-Bus session bus
#   adwaita-icon-theme shared-mime-info -> GTK dialog icons and mime types
ARG REQUIRED_PACKAGES="\
    mesa-vulkan-drivers libvulkan1 libgbm1 libegl1 libgles2 libgl1-mesa-dri \
    libnvidia-egl-wayland1 libnvidia-egl-gbm1 \
    libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libxcb1 \
    libfontconfig1 \
    gamescope matchbox-window-manager \
    fontconfig fonts-noto-cjk \
    xdg-desktop-portal xdg-desktop-portal-gtk \
    dbus dbus-user-session \
    adwaita-icon-theme shared-mime-info \
    "

# The kisak-mesa PPA provides a newer Mesa build.
# If you do not need the newest driver, this whole block can be replaced with:
#   RUN apt-get update -y && \
#       apt-get install -y --no-install-recommends $REQUIRED_PACKAGES && \
#       rm -rf /var/lib/apt/lists/*
RUN apt-get update -y && \
    apt-get install -y --no-install-recommends software-properties-common && \
    add-apt-repository -y ppa:kisak/kisak-mesa && \
    apt-get update -y && \
    apt-get install -y --no-install-recommends $REQUIRED_PACKAGES && \
    apt-get remove -y --purge software-properties-common && \
    apt-get autoremove -y && \
    rm -f /etc/apt/sources.list.d/kisak-ubuntu-kisak-mesa-*.sources && \
    rm -rf /var/lib/apt/lists/*

#################################
# xdg-desktop-portal configuration
#################################
# Without a full desktop environment, explicitly select the GTK backend so the
# file picker works.
RUN mkdir -p /usr/share/xdg-desktop-portal && \
    printf '[preferred]\ndefault=gtk\n' > /usr/share/xdg-desktop-portal/portals.conf

ENV XDG_CURRENT_DESKTOP=GNOME

# C.UTF-8 is sufficient; the locales package is not required.
ENV LANG=C.UTF-8

# gamescope is installed under /usr/games.
ENV PATH="/usr/games/:${PATH}"

# The app container runs as root; the game library is a separate bind mount.
ENV PUID=0 \
    PGID=0 \
    UNAME="root"

#################################
# Startup scripts and the app binary
#################################
COPY --chmod=755 docker/app/scripts/init-gamescope.sh /etc/cont-init.d/init-gamescope.sh
COPY --chmod=755 docker/app/scripts/launch-comp.sh /opt/gow/launch-comp.sh
COPY --chmod=755 docker/app/scripts/gamescope-launcher.sh /opt/gow/gamescope-launcher.sh
COPY --chmod=755 docker/app/scripts/startup.sh /opt/gow/startup.sh
COPY --chmod=755 docker/app/scripts/startup-app.sh /opt/gow/startup-app.sh
COPY docker/app/config /opt/gow/config

COPY docker/app/overlay /

# The GPUI app binary produced by the build stage.
COPY --from=builder /src/target/release/wolfshelf /usr/local/bin/wolfshelf
COPY --from=builder /src/target/release/wolfshelf-admin /usr/local/bin/wolfshelf-admin

# Default working directory is the 'retro' user's home.
WORKDIR ${HOME}
