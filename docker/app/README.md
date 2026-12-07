# Wolfshelf app image

A multi-stage image that builds one of the two Wolfshelf GUIs and packages the
compiled binary into the [Games on Whales](https://github.com/games-on-whales/wolf)
base image, where it runs as the streaming app entrypoint. The `APP` build arg
selects which one:

| `APP`         | Source          | Binary                  |
| ------------- | --------------- | ----------------------- |
| `client` (default) | `crates/client` | `wolfshelf`        |
| `admin`       | `crates/admin`  | `wolfshelf-admin`        |

The admin build additionally installs and starts `xdg-desktop-portal` /
`xdg-desktop-portal-gtk` for its file picker; the client build does not need
them.

The build has two stages:

1. **builder** — installs the Rust toolchain inside the same base image and runs
   `cargo build --release --locked -p wolfshelf-${APP}`.
2. **runtime** — the Wolf base image with Mesa set up (plus the portal packages
   for `APP=admin`), with the binary copied to `/usr/local/bin/wolfshelf-app`.
   `scripts/startup-app.sh` launches it.

## Prerequisites

- Docker or Podman with BuildKit enabled.
- Network access to pull the base image (`ghcr.io/games-on-whales/base:edge`)
  and to download the Rust toolchain and crates during the build.
- The build context **must be the repository root**, so the Cargo workspace
  (`Cargo.toml`, `Cargo.lock`, `crates/`) is available to `COPY`.
- No local Rust toolchain is required; compilation happens inside the image.

## Build

Run from the repository root:

```bash
# Client GUI (default)
docker build -f docker/app/Dockerfile -t wolfshelf-client:latest .

# Admin GUI (adds the xdg-desktop-portal file picker)
docker build -f docker/app/Dockerfile --build-arg APP=admin -t wolfshelf-admin:latest .
```

With Podman:

```bash
podman build -f docker/app/Dockerfile -t wolfshelf-client:latest .
podman build -f docker/app/Dockerfile --build-arg APP=admin -t wolfshelf-admin:latest .
```

Override the base image (use any tag that exists on GHCR):

```bash
docker build -f docker/app/Dockerfile \
  --build-arg BASE_IMAGE=ghcr.io/games-on-whales/base:edge \
  -t wolfshelf-client:latest .
```

The build relies on the repository's `.dockerignore`, which keeps the large
`target/` directory and `.git/` out of the build context.

## Using the image with Wolf

The image is a **docker runner image**: it is what Wolf starts inside a stream
session. Point Wolfshelf at it under **Settings → Wolf → Launch image**
(`wolfshelf-client:latest`, or a registry path such as
`ghcr.io/<you>/wolfshelf-client:latest`). When you start a game, Wolfshelf calls
Wolf's `POST /api/v1/runners/start` with this image.

Notes:

- The tag must be reachable by the Wolf/Podman daemon on the host — build it
  locally on that host, or push it to a registry the host can pull from.
- The app connects directly to Wolf's Wayland compositor; no X server,
  gamescope, or sway is started (see `scripts/launch-comp.sh`).
- A game directory is mounted at `/games/<id>` by Wolfshelf when launching.

## Local testing (without Wolf)

Two compose files run the image on your desktop, attached to the host Wayland
session, so you can try the GUI locally without a Wolf server.

### Podman

```bash
podman-compose -f docker/app/podman-compose.yml up --build
```

Set `WOLFSHELF_APP=admin` to build/run the admin GUI instead of the client:

```bash
WOLFSHELF_APP=admin podman-compose -f docker/app/podman-compose.yml up --build
```

`podman-compose.yml` uses Podman's `group_add: keep-groups` so the container
keeps your host supplementary groups (needed to access `/dev/dri`), and
bind-mounts the host `/dev` tree.

### Docker

```bash
docker compose -f docker/app/docker-compose.yml up --build
```

`docker-compose.yml` runs with `cap_add: ALL` and `seccomp:unconfined`, and
passes `/dev/dri` as a device instead of bind-mounting the whole `/dev`.

### Common behaviour

- Builds the image (`context: ../../`, `dockerfile: docker/app/Dockerfile`).
- Mounts the host Wayland socket `${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}` into the
  container as `/tmp/${WAYLAND_DISPLAY}` and sets `XDG_RUNTIME_DIR=/tmp`.
- Uses `ipc: host`.
- Persists app data by bind-mounting host `/tmp/wolfshelf-data` onto the app's
  home directory (`/home/retro`).

Requirements: a Wayland session (`XDG_RUNTIME_DIR` and `WAYLAND_DISPLAY`
exported) and a GPU under `/dev/dri`.

Stop and remove the container with the matching file:

```bash
podman-compose -f docker/app/podman-compose.yml down
# or
docker compose -f docker/app/docker-compose.yml down
```

## Layout

| File                          | Purpose                                              |
| ----------------------------- | ---------------------------------------------------- |
| `Dockerfile`                  | Multi-stage build and runtime setup                  |
| `podman-compose.yml`          | Local (no Wolf) test setup for Podman                |
| `docker-compose.yml`          | Local (no Wolf) test setup for Docker                |
| `scripts/startup.sh`          | Wolf entrypoint; delegates to `startup-app.sh`       |
| `scripts/startup-app.sh`      | Launches `wolfshelf-app` via the launcher            |
| `scripts/launch-comp.sh`      | `launcher()` helper: D-Bus session; portal for `APP=admin` |

## Troubleshooting

- **ABI / glibc mismatch** — the builder stage intentionally uses the same
  `BASE_IMAGE` as the runtime stage so the binary matches the runtime libraries.
  Keep `BASE_IMAGE` identical for both stages (pass it once via `--build-arg`).
- **Native dependency errors** — the builder installs `build-essential`,
  `pkg-config`, `cmake`, `clang`/`libclang-dev`, and the Wayland/xkbcommon/
  fontconfig/Vulkan headers. If a crate needs another system library, add its
  `-dev` package to the builder stage.
- **Slow rebuilds** — cargo caches are not preserved between builds. For faster
  iteration, mount BuildKit cache directories for `/root/.cargo/registry` and
  `/src/target` with `--mount=type=cache`.
