#!/bin/sh
# Packed as `bin/ffplay` in the Debian trial. Fills the screen with the video player.
# The sound player and version checks run unchanged. `exec` leaves no shell in between,
# so stopping the process that openplayd started stops the real player.
player=${REAL_FFPLAY:-/usr/bin/ffplay}
for argument; do
    case $argument in
    -nodisp | -version) exec "$player" "$@" ;;
    esac
done
exec "$player" -fs "$@"
