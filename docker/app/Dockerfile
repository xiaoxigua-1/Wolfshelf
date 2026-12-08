# syntax=docker/dockerfile:1
#
# Multi-stage build for the Wolfshelf GUI.
#
# Build with the repository root as the build context so the workspace sources
# are available. `APP` selects which GUI is compiled and packaged:
#
#   docker build -f docker/app/Dockerfile --build-arg APP=client -t wolfshelf-client .
#   docker build -f docker/app/Dockerfile --build-arg APP=admin  -t wolfshelf-admin .
#
ARG BASE_IMAGE=ghcr.io/games-on-whales/base:edge

#################################
# Build stage: compile the selected GUI (crates/client or crates/admin)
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

# Build BOTH GUIs in one layer. The expensive compile then does not depend on
# APP, so building the client and the admin image from the same source tree
# compiles once and only re-runs the small selection step below.
RUN cargo build --release --locked -p wolfshelf-client -p wolfshelf-admin

# Select the GUI *after* the build so switching APP never recompiles. The case
# also rejects a mistyped APP instead of silently packaging the wrong binary,
# and the fixed output name lets the runtime stage stay APP-agnostic.
ARG APP=client
RUN set -eux; \
    case "${APP}" in \
        client) BIN=wolfshelf ;; \
        admin) BIN=wolfshelf-admin ;; \
        *) echo "APP must be 'client' or 'admin' (got '${APP}')" >&2; exit 1 ;; \
    esac; \
    test -x "target/release/${BIN}"; \
    cp "target/release/${BIN}" /opt/wolfshelf-app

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
# D-Bus session bus (both apps run under dbus-run-session):
#   dbus dbus-user-session
# File picker (admin app only, it has file dialogs):
#   xdg-desktop-portal xdg-desktop-portal-gtk
#   adwaita-icon-theme shared-mime-info -> GTK dialog icons and mime types
ARG REQUIRED_PACKAGES="\
    mesa-vulkan-drivers libvulkan1 libgbm1 libegl1 libgles2 libgl1-mesa-dri \
    libnvidia-egl-wayland1 libnvidia-egl-gbm1 \
    libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libxcb1 \
    libfontconfig1 \
    fontconfig fonts-noto-cjk \
    dbus dbus-user-session \
    "
ARG PORTAL_PACKAGES="\
    xdg-desktop-portal xdg-desktop-portal-gtk \
    adwaita-icon-theme shared-mime-info \
    "

# The kisak-mesa PPA provides a newer Mesa build.
# If you do not need the newest driver, this whole block can be replaced with:
#   RUN apt-get update -y && \
#       apt-get install -y --no-install-recommends $REQUIRED_PACKAGES && \
#       rm -rf /var/lib/apt/lists/*
ARG APP=client
RUN apt-get update -y && \
    apt-get install -y --no-install-recommends software-properties-common && \
    add-apt-repository -y ppa:kisak/kisak-mesa && \
    apt-get update -y && \
    PACKAGES="$REQUIRED_PACKAGES"; \
    if [ "$APP" = "admin" ]; then PACKAGES="$PACKAGES $PORTAL_PACKAGES"; fi; \
    apt-get install -y --no-install-recommends $PACKAGES && \
    apt-get remove -y --purge software-properties-common && \
    apt-get autoremove -y && \
    rm -f /etc/apt/sources.list.d/kisak-ubuntu-kisak-mesa-*.sources && \
    rm -rf /var/lib/apt/lists/*

#################################
# xdg-desktop-portal configuration
#################################
# Without a full desktop environment, explicitly select the GTK backend so the
# file picker works.
RUN if [ "$APP" = "admin" ]; then \
        mkdir -p /usr/share/xdg-desktop-portal && \
        printf '[preferred]\ndefault=gtk\n' > /usr/share/xdg-desktop-portal/portals.conf; \
    fi

ENV XDG_CURRENT_DESKTOP=GNOME

# C.UTF-8 is sufficient; the locales package is not required.
ENV LANG=C.UTF-8

# The app container runs as root; the game library is a separate bind mount.
ENV PUID=0 \
    PGID=0 \
    UNAME="root"

# Tells the launcher whether to start the xdg-desktop-portal services.
ENV WOLFSHELF_APP=${APP}
# Makes it easy to see which GUI an image was built with:
#   podman inspect --format '{{index .Config.Labels "wolfshelf.app"}}' <image>
LABEL wolfshelf.app=${APP}

#################################
# Startup scripts and the app binary
#################################
COPY --chmod=755 docker/app/scripts/launch-comp.sh /opt/gow/launch-comp.sh
COPY --chmod=755 docker/app/scripts/startup.sh /opt/gow/startup.sh
COPY --chmod=755 docker/app/scripts/startup-app.sh /opt/gow/startup-app.sh
COPY docker/app/config /opt/gow/config

COPY docker/app/overlay /

# The selected GPUI binary produced by the build stage.
COPY --from=builder /opt/wolfshelf-app /usr/local/bin/wolfshelf-app

# Default working directory is the 'retro' user's home.
WORKDIR ${HOME}
