# Wolfshelf app image

A multi-stage image that builds the Wolfshelf GUI (`crates/app`) and packages
the compiled binary into the [Games on Whales](https://github.com/games-on-whales/wolf)
base image, where it runs as the streaming app entrypoint.

The build has two stages:

1. **builder** — installs the Rust toolchain inside the same base image and runs
   `cargo build --release --locked -p wolfshelf`.
2. **runtime** — the Wolf base image with Mesa / xdg-desktop-portal set up, plus
   the binary copied to `/usr/local/bin/wolfshelf`. `scripts/startup-app.sh`
   launches it.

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
docker build -f docker/app/Dockerfile -t wolfshelf-app:latest .
```

With Podman:

```bash
podman build -f docker/app/Dockerfile -t wolfshelf-app:latest .
```

Override the base image (use any tag that exists on GHCR):

```bash
docker build -f docker/app/Dockerfile \
  --build-arg BASE_IMAGE=ghcr.io/games-on-whales/base:edge \
  -t wolfshelf-app:latest .
```

The build relies on the repository's `.dockerignore`, which keeps the large
`target/` directory and `.git/` out of the build context.

## Using the image with Wolf

The image is a **docker runner image**: it is what Wolf starts inside a stream
session. Point Wolfshelf at it under **Settings → Wolf → Launch image**
(`wolfshelf-app:latest`, or a registry path such as
`ghcr.io/<you>/wolfshelf-app:latest`). When you start a game, Wolfshelf calls
Wolf's `POST /api/v1/runners/start` with this image.

Notes:

- The tag must be reachable by the Wolf/Podman daemon on the host — build it
  locally on that host, or push it to a registry the host can pull from.
- The app connects directly to Wolf's Wayland compositor; no X server,
  gamescope, or sway is started (see `scripts/launch-comp.sh`).
- A game directory is mounted at `/games/<id>` by Wolfshelf when launching.

## Local testing (without Wolf)

`docker/app/compose.yml` runs the image on your desktop, attached to the host
Wayland session, so you can try the GUI locally without a Wolf server. Run it
from the repository root:

```bash
podman-compose -f docker/app/compose.yml up --build
```

Requirements:

- A Wayland session: `XDG_RUNTIME_DIR` and `WAYLAND_DISPLAY` must be exported
  (they normally are on a Wayland desktop).
- Podman (the compose file uses `group_add: keep-groups` and `ipc: host`).
- A GPU exposed under `/dev/dri`.

What the compose file does:

- Builds the image (`context: ../../`, `dockerfile: docker/app/Dockerfile`).
- Mounts the host Wayland socket `${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}` into the
  container as `/tmp/${WAYLAND_DISPLAY}` and sets `XDG_RUNTIME_DIR=/tmp`.
- Bind-mounts host `/dev` (GPU and input devices) and uses `ipc: host`.
- Persists app data by bind-mounting host `/tmp/wolfshelf-data` onto the app's
  home directory (`/home/retro`).
- `group_add: keep-groups` keeps your host supplementary groups so the
  container can access the GPU device.

Stop and remove it with:

```bash
podman-compose -f docker/app/compose.yml down
```

## Layout

| File                          | Purpose                                              |
| ----------------------------- | ---------------------------------------------------- |
| `Dockerfile`                  | Multi-stage build and runtime setup                  |
| `compose.yml`                 | Local (no Wolf) test setup attached to host Wayland  |
| `scripts/startup.sh`          | Wolf entrypoint; delegates to `startup-app.sh`       |
| `scripts/startup-app.sh`      | Launches `wolfshelf` via the launcher                |
| `scripts/launch-comp.sh`      | `launcher()` helper: D-Bus session + xdg-desktop-portal |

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
