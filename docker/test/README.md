# Test Environment (Docker Compose)

Local test environment for [Wolf](https://github.com/games-on-whales/wolf) — the
Games-on-Whales game streaming server that streams virtual desktops/apps to
Moonlight clients. Wolf runs as a single container and spawns additional
containers on demand (one per streaming session).

## Prerequisites

- **Linux host** with a GPU render node (`/dev/dri`)
- **Podman** with the API socket enabled:
  ```bash
  systemctl --user enable --now podman.socket
  # socket must exist at /var/run/podman/podman.sock (see compose.yaml)
  ```
  For Docker instead, change the socket mount to `/var/run/docker.sock`.
- `uinput` / `uhid` kernel modules (virtual input devices for streaming sessions):
  ```bash
  sudo modprobe uinput uhid
  ```
- Docker Compose v2 (or `podman-compose`)

> **Security note:** mounting the container socket gives Wolf root-equivalent
> control over your container infrastructure. Only run this on a trusted
> machine / test host.

## Usage

```bash
cd docker/test
docker compose up -d      # start Wolf
docker compose logs -f    # follow logs
docker compose down       # stop
```

Wolf uses `network_mode: host`, so no port mapping is needed. Default ports
(see [Wolf quickstart](https://games-on-whales.github.io/wolf/stable/user/quickstart.html)):

| Port        | Purpose |
|-------------|---------|
| 47984/tcp   | HTTPS   |
| 47989/tcp   | HTTP    |
| 47999/udp   | Control |
| 48010/tcp   | RTSP    |
| 48100/udp   | Video   |
| 48200/udp   | Audio   |

Pair from any Moonlight client on the LAN; the server shows up as "Wolf".

## Configuration

- `./wolf/` is mounted as `/etc/wolf` — Wolf's config directory
  (`config.toml`, app profiles, pairing state). It is created on first run.
- Pairing keys and runtime state live in this directory. Commit only
  intentional config (e.g. `config.toml`); keep secrets/state out of git.

## Reproducibility conventions

- Pin image tags. The current `ghcr.io/games-on-whales/wolf:stable` is a
  **rolling tag** (latest monthly release). For a fully reproducible setup,
  pin a monthly release instead, e.g. `wolf:v2025.11`.
- Keep all environment definition files in git; never commit secrets.
- Host paths (`/dev`, podman socket) are Linux/Podman-specific — adjust the
  compose file when running elsewhere.
