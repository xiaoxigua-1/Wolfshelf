# Wolfshelf app image

A multi-stage image that builds one of the two Wolfshelf GUIs and packages the
compiled binary into the [Games on Whales](https://github.com/games-on-whales/wolf)
base image. The `APP` build arg selects which one:

| `APP`              | Source          | Binary           |
| ------------------ | --------------- | ---------------- |
| `client` (default) | `crates/client` | `wolfshelf`      |
| `admin`            | `crates/admin`  | `wolfshelf-admin` |

The build has two stages:

1. **builder** — installs the Rust toolchain inside the same base image and
   compiles **both** GUIs in one cached layer
   (`cargo build ... -p wolfshelf-client -p wolfshelf-admin`), then copies the
   binary selected by `APP` under a fixed name. Switching `APP` therefore only
   re-runs that tiny copy step, not the compile.
2. **runtime** — the Wolf base image with Mesa set up, with the binary copied
   to `/usr/local/bin/wolfshelf-app`.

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

## Troubleshooting the build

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
