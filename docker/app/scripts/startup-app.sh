#!/bin/bash
set -e

# Default gamescope virtual resolution/refresh; all can be overridden via env.
export GAMESCOPE_WIDTH=${GAMESCOPE_WIDTH:-1920}
export GAMESCOPE_HEIGHT=${GAMESCOPE_HEIGHT:-1080}
export GAMESCOPE_REFRESH=${GAMESCOPE_REFRESH:-60}

# `-b` is gamescope's borderless fullscreen mode.
GAMESCOPE_MODE=${GAMESCOPE_MODE:-"-b"}

source /opt/gow/launch-comp.sh

# Launch the Wolfshelf GUI binary installed by the Dockerfile.
launcher wolfshelf
