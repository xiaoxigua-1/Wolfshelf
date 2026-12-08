# Wolfshelf app image

A multi-stage image that builds one of the two Wolfshelf GUIs and packages the
compiled binary into the [Games on Whales](https://github.com/games-on-whales/wolf)
base image, where it runs as the streaming app entrypoint. The `APP` build arg
selects which one:

| `APP`         | Source          | Binary                  |
| ------------- | --------------- | ----------------------- |
| `client` (default) | `crates/client` | `wolfshelf`        |
| `admin`       | `crates/admin`  | `wolfshelf-admin`        |

File and folder dialogs are drawn by the app itself (a gpui-kit picker), so
neither app needs `xdg-desktop-portal` or GTK at runtime.

The build has two stages:

1. **builder** — installs the Rust toolchain inside the same base image and
   compiles **both** GUIs in one cached layer
   (`cargo build ... -p wolfshelf-client -p wolfshelf-admin`), then copies the
   binary selected by `APP` under a fixed name. Switching `APP` therefore only
   re-runs that tiny copy step, not the compile.
2. **runtime** — the Wolf base image with Mesa set up, with the binary copied
   to `/usr/local/bin/wolfshelf-app`. `scripts/startup-app.sh` launches it.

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

# Admin GUI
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
session, so the container is created and managed by Wolf — do not launch it by
hand. Point Wolfshelf at it under **Settings → Wolf → Launch image**
(`wolfshelf-client:latest`, or a registry path such as
`ghcr.io/<you>/wolfshelf-client:latest`). When you start a game, Wolfshelf calls
Wolf's `POST /api/v1/runners/start` with this image.

Notes:

- The tag must be reachable by the Wolf/Podman daemon on the host — build it
  locally on that host, or push it to a registry the host can pull from.
- The app connects directly to Wolf's Wayland compositor; no X server,
  gamescope, or sway is started (see `scripts/launch-comp.sh`).
- A game directory is mounted at `/games/<id>` by Wolfshelf when launching.

## Layout

| File                          | Purpose                                              |
| ----------------------------- | ---------------------------------------------------- |
| `Dockerfile`                  | Multi-stage build and runtime setup                  |
| `scripts/startup.sh`          | Wolf entrypoint; delegates to `startup-app.sh`       |
| `scripts/startup-app.sh`      | Launches `wolfshelf-app` via the launcher            |
| `scripts/launch-comp.sh`      | `launcher()` helper: starts a D-Bus session |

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

## Configuration

Both apps store their TOML configs in the container's config directory
(`$HOME/.config/wolfshelf/default-config.toml` for the client,
`$HOME/.config/wolfshelf-admin/default-config.toml` for the admin). These
environment variables relocate that data:

| Variable                     | Used by        | Purpose                                                        |
| ---------------------------- | -------------- | -------------------------------------------------------------- |
| `WOLFSHELF_CLIENT_CONFIG_DIR`| client         | Directory for the client's settings, database and image cache.  |
| `WOLFSHELF_ADMIN_CONFIG_DIR` | admin          | Directory for the admin's settings and library database.        |
| `WOLFSHELF_LIBRARY_FILE`     | client         | Read the game library TOML that the admin app writes.           |
| `WOLFSHELF_USER_CONFIG_DIR`  | admin          | Directory holding the per-user `user-<hash>.toml` files.        |

Set them through Wolf's app environment when you mount those paths into the
container, e.g. so the admin user manager edits the same user configs the
client reads.
