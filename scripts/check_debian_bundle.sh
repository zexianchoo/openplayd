#!/bin/bash
# Checks the packed Debian build in a disposable Debian 13 container with no network.
# Run from the repository root with Docker, for example in CI:
#   scripts/check_debian_bundle.sh openplayd-debian13-x86_64.tar.gz
# It uses a headless labwc session and a PulseAudio null output, not a TV or PipeWire.
set -euo pipefail

prepare_image() {
    docker build -t openplayd-debian-check - <<'D'
FROM debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends \
    ffmpeg labwc wlr-randr pulseaudio pulseaudio-utils iproute2 procps util-linux bsdutils \
    libgl1-mesa-dri libegl1 libegl-mesa0 && useradd -m tv
D
}

if [[ ${1-} != --inside ]]; then
    # CI can split setup and testing on the same ephemeral runner. Local use stays one command.
    case ${1-} in
        --prepare) prepare_image; exit 0 ;;
        --prepared) bundle=$(realpath "$2") ;;
        *) bundle=$(realpath "$1"); prepare_image ;;
    esac
    here=$(cd "$(dirname "$0")" && pwd)
    # Announcements stay inside this container.
    exec docker run --rm --network none --cap-add NET_ADMIN \
        -v "$bundle:/bundle.tar.gz:ro" -v "$here:/scripts:ro" \
        openplayd-debian-check bash /scripts/check_debian_bundle.sh --inside
fi

if [[ $(id -u) == 0 ]]; then
    ip link add lan0 type veth peer name lan1
    ip link set lan1 up
    ip address add 198.51.100.10/24 dev lan0
    ip link set lan0 up
    ip route add default via 198.51.100.1
    install -d -m 700 -o tv -g tv /run/user/1000
    exec runuser -u tv -- env HOME=/home/tv XDG_RUNTIME_DIR=/run/user/1000 bash "$0" --inside
fi

cd "$HOME"
tar xzf /bundle.tar.gz
cd openplayd-debian13-x86_64
trap 'status=$?; ((status == 0)) || tail -n 60 "$HOME"/*.log; exit $status' EXIT

passes() { "$@" >"$HOME/last.log" 2>&1; }
refuses() { # expected message, then the command
    local message=$1
    shift
    if passes "$@"; then echo "expected a refusal: $message"; exit 1; fi
    grep -qF -- "$message" "$HOME/last.log" || { echo "expected: $message"; exit 1; }
    echo "refused: $message"
}
in_terminal() { script -qec "$*" /dev/null </dev/null; }
wait_for() {
    for _ in {1..100}; do
        "$@" >/dev/null 2>&1 && return
        sleep 0.1
    done
    echo "timed out: $*"
    exit 1
}

refuses "no Wayland session" ./try_mirror.sh check
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 labwc >"$HOME/labwc.log" 2>&1 &
wait_for test -S "$XDG_RUNTIME_DIR/wayland-0"
refuses "cannot open the sound output" ./try_mirror.sh check
pulseaudio -n --daemonize=yes --exit-idle-time=-1 -L module-native-protocol-unix \
    -L "module-null-sink sink_name=tv sink_properties=device.description=TestTV"
wait_for pactl info

passes ./try_mirror.sh check
cat "$HOME/last.log"
passes env OUTPUT=TestTV ./try_mirror.sh check
refuses "cannot open the sound output: Missing" env OUTPUT=Missing ./try_mirror.sh check
refuses "no LAN address found" env ADDRESS=203.0.113.9 ./try_mirror.sh check
refuses "run this in a terminal" ./try_mirror.sh start
refuses "of memory is available" env MIN_MEMORY_MB=99999999 ./try_mirror.sh check

# The packed ffplay adds -fs for video only, and becomes the player instead of its parent.
printf '#!/bin/sh\necho "$$ $*"\n' >"$HOME/player"
chmod +x "$HOME/player"
wrapped() { # expected arguments, then the given ones
    local expected=$1
    shift
    REAL_FFPLAY="$HOME/player" bin/ffplay "$@" >"$HOME/last.log" &
    local pid=$!
    wait "$pid"
    [[ $(<"$HOME/last.log") == "$pid $expected" ]] || { echo "wrapper: expected $expected"; exit 1; }
}
wrapped "-fs -x 960 -f h264 -i -" -x 960 -f h264 -i -
wrapped "-hide_banner -nodisp -f s16le -i -" -hide_banner -nodisp -f s16le -i -
wrapped "-version" -version
echo "wrapper: full screen for video only"

# A stand-in process with UxPlay's name must block the start and survive it.
cp /bin/sleep "$HOME/uxplay"
"$HOME/uxplay" 300 &
fake=$!
wait_for pgrep -x uxplay
passes ./try_mirror.sh check
grep -q "note  UxPlay: process $fake" "$HOME/last.log"
refuses "UxPlay: process $fake" in_terminal ./try_mirror.sh start
kill -0 "$fake"
kill "$fake"
wait "$fake" || true

# So must a service that systemd is about to restart. This stands in for systemd.
mkdir "$HOME/stub"
cat >"$HOME/stub/systemctl" <<'S'
#!/bin/sh
case "$2" in
list-units) [ ! -e "$HOME/active" ] || echo "tv-airplay.service loaded activating auto-restart UxPlay" ;;
list-unit-files) echo "tv-airplay.service enabled enabled" ;;
start) [ "$3" = tv-airplay.service ] && ! pgrep -x 'openplayd|ffplay' && touch "$HOME/active" ;;
is-active) [ -e "$HOME/active" ] ;;
*) exit 1 ;;
esac
S
chmod +x "$HOME/stub/systemctl"
export PATH="$HOME/stub:$PATH"
touch "$HOME/active"
refuses "service tv-airplay.service" in_terminal ./try_mirror.sh start
rm "$HOME/active"

# The real start, in a pseudo-terminal, stopped with the signal that Ctrl+C sends.
launch() {
    rm -f "$HOME/start.log"
    sleep 60 | script -qefc "./try_mirror.sh start" "$HOME/start.log" >/dev/null &
    wait_for grep -q "RTSP on 198.51.100.10:7000" "$HOME/start.log"
    pid=$(pgrep -x openplayd)
}
launch
tr '\0' '\n' <"/proc/$pid/environ" | grep -x SDL_VIDEODRIVER=wayland
tr '\0' ' ' <"/proc/$pid/cmdline"
echo
refuses "TCP port 7000 is in use" ./try_mirror.sh check
kill -INT "$pid"
wait_for grep -q 'COMMAND_EXIT_CODE="0"' "$HOME/start.log"
echo "started and stopped cleanly"
export DIRECT=1
launch
tr '\0' ' ' <"/proc/$pid/cmdline" | grep -- ' --direct --sound'
kill -INT "$pid"
wait_for grep -q 'COMMAND_EXIT_CODE="0"' "$HOME/start.log"
unset DIRECT
echo "started with videos by URL"

# One command goes back to UxPlay after a lost terminal, a crash or no stop at all.
cp /bin/sleep "$HOME/ffplay"
for ending in HUP KILL none; do
    launch
    # A player like the ones openplayd starts, left behind and ignoring Ctrl+C's signal.
    env "OPENPLAYD_TRIAL=$PWD" bash -c 'trap "" INT; exec -a ffplay "$0" 300' "$HOME/ffplay" &
    player=$!
    if [[ $ending != none ]]; then
        kill -"$ending" "$pid"
        wait_for bash -c "! pgrep -x openplayd"
    fi
    passes ./try_mirror.sh back
    if pgrep -x 'openplayd|ffplay'; then echo "a process survived"; exit 1; fi
    grep -q "tv-airplay.service is running" "$HOME/last.log"
    wait "$player" || true
    rm "$HOME/active"
    echo "went back after: $ending"
done

# Debian's ffplay must accept the video options in src/output/player.rs, and draw a Wayland window.
ffmpeg -v error -f lavfi -i testsrc=size=1920x1080:rate=30:duration=10 -c:v libx264 \
    -pix_fmt yuv420p -bf 0 -f h264 "$HOME/clip.h264"
WAYLAND_DISPLAY=wayland-0 SDL_VIDEODRIVER=wayland WAYLAND_DEBUG=1 bin/ffplay \
    -hide_banner -loglevel error -autoexit -flags low_delay -probesize 32 -analyzeduration 0 \
    -framerate 60 -sync video -framedrop -vf setpts=N/1000/TB -x 960 -y 540 -window_title openplayd \
    -f h264 -i - <"$HOME/clip.h264" >"$HOME/window.log" 2>&1 &
video=$!
# Match the receiver's fixed 44-byte header, without FFmpeg's extra WAV metadata.
{ head -c 44 /dev/zero; ffmpeg -v error -f lavfi -i anullsrc=r=44100:cl=stereo -t 3 -f s16le -; } |
    bin/ffplay -hide_banner -loglevel error -autoexit -nodisp -fflags nobuffer \
        -probesize 32 -analyzeduration 0 -f s16le -sample_rate 44100 -ch_layout stereo \
        -skip_initial_bytes 44 -i - &
sound=$!
# Peak memory of each player, which the limit in try_mirror.sh is based on.
while kill -0 "$video" 2>/dev/null || kill -0 "$sound" 2>/dev/null; do
    for pid in $video $sound; do
        peak=$(awk '$1 == "VmHWM:" { print int($2 / 1024) }' "/proc/$pid/status" 2>/dev/null) || continue
        [[ -z $peak ]] || echo "$peak" >"$HOME/peak-$pid"
    done
    sleep 0.1
done
wait "$video"
wait "$sound"
echo "peak memory: video player $(<"$HOME/peak-$video") MB, sound player $(<"$HOME/peak-$sound") MB"
grep -q 'set_fullscreen(' "$HOME/window.log"
grep -q 'set_title("openplayd")' "$HOME/window.log"
grep -Eq 'wl_surface[@#][0-9]+\.attach\(wl_buffer' "$HOME/window.log"
echo "ffplay drew full screen in a headless Wayland session"
