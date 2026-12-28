#!/bin/bash
# Checks a Debian Wayland machine, then starts `openplayd --mirror --sound` in this terminal.
# It never stops UxPlay, and starts it again only when asked with `back`.
#
#   ./try_mirror.sh check   report every problem and start nothing
#   ./try_mirror.sh start   the same checks, then run openplayd until Ctrl+C
#   ./try_mirror.sh back    stop openplayd if it still runs, then start UxPlay's service
#
# Optional variables: ADDRESS (LAN IPv4 address), PORT (default 7000), OUTPUT (exact
# sound output name, default: the system's default output) and, for `back`, SERVICE
# (UxPlay's user service, found by its name if there is only one).
# DIRECT=1 also plays clear videos that a sender names by URL, which no Apple device has tried.
# MIN_MEMORY_MB replaces the memory limit below.
set -u

mode=${1-}
if [[ $# != 1 || ! $mode =~ ^(check|start|back)$ ]]; then
    echo "usage: [ADDRESS=IP] [PORT=N] [OUTPUT=NAME] $0 check|start, or [SERVICE=NAME] $0 back" >&2
    exit 64
fi
folder=$(cd "$(dirname "$0")" && pwd)
openplayd=$folder/openplayd
port=${PORT:-7000}
address=${ADDRESS:-}
output=${OUTPUT:-}
direct=()
[[ ${DIRECT:-0} == 1 ]] && direct=(--direct)
# Room for both players and openplayd's video queue. See design.md for the measurement.
min_memory=${MIN_MEMORY_MB:-400}
failed=0
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
ok() { echo "ok    $*"; }
note() { echo "note  $*"; }
bad() { echo "FAIL  $*"; failed=1; }

# Prints what shows that UxPlay is running. The service is also checked, because it
# may be between restarts with no process.
uxplay() {
    local pid units
    for pid in $(pgrep -x uxplay); do
        echo "process $pid"
    done
    if command -v systemctl >/dev/null; then
        if units=$(systemctl --user list-units --plain --no-legend --type=service \
            --state=active,activating,reloading,deactivating '*airplay*' '*uxplay*' 2>/dev/null); then
            awk 'NF { print "service " $1 }' <<<"$units"
        else
            echo "unknown (cannot ask systemd for this user's services)"
        fi
    fi
}

check_uxplay() {
    local found
    command -v pgrep >/dev/null || { bad "pgrep is missing: sudo apt install procps"; return; }
    found=$(uxplay | paste -sd, -)
    if [[ -z $found ]]; then
        ok "UxPlay is not running"
    elif [[ $mode == check ]]; then
        note "UxPlay: $found. Stop it yourself before 'start', which refuses to run beside it"
    else
        bad "UxPlay: $found. Stop it yourself first, for example: systemctl --user stop <its service>"
    fi
}

if [[ $(id -u) == 0 ]]; then
    bad "run this as the user who owns the desktop session, not as root"
fi

# Process IDs of this folder's openplayd and of players started by it. They inherit
# OPENPLAYD_TRIAL, so no other ffplay is taken for one of them.
leftovers() {
    local pid
    for pid in $(pgrep -u "$(id -u)" -x 'openplayd|ffplay'); do
        if [[ $(readlink "/proc/$pid/exe") == "$openplayd"* ]] ||
            tr '\0' '\n' 2>/dev/null <"/proc/$pid/environ" | grep -qxF "OPENPLAYD_TRIAL=$folder"; then
            echo "$pid"
        fi
    done
}

go_back() {
    local service=${SERVICE:-} pids signal try
    if [[ -z $service ]]; then
        service=$(systemctl --user list-unit-files --plain --no-legend --type=service \
            '*airplay*' '*uxplay*' | awk 'NF { print $1 }')
        if [[ -z $service || $service == *$'\n'* ]]; then
            bad "expected one UxPlay service, found: ${service:-none}. Set SERVICE to its name"
            return
        fi
    fi
    # Ctrl+C's signal first, so that openplayd withdraws its name from the network.
    for signal in INT KILL; do
        for try in {1..50}; do
            pids=$(leftovers)
            [[ -z $pids ]] && break 2
            # shellcheck disable=SC2086 # one argument for each process
            [[ $try == 1 ]] && kill -"$signal" $pids 2>/dev/null
            sleep 0.1
        done
    done
    pids=$(leftovers)
    if [[ -n $pids ]]; then
        bad "openplayd or its players are still running: ${pids//$'\n'/ }. $service was not started"
        return
    fi
    ok "openplayd and its players are not running"
    systemctl --user start "$service"
    if systemctl --user is-active --quiet "$service"; then
        ok "$service is running"
    else
        bad "$service did not start. See: systemctl --user status $service"
    fi
}
if [[ $mode == back ]]; then
    [[ $failed == 1 ]] || go_back
    exit "$failed"
fi

if [[ $mode == start && ! ( -t 0 && -t 1 ) ]]; then
    bad "run this in a terminal, which is where the pairing PIN is shown (with ssh, add -t)"
fi
check_uxplay
if [[ $mode == start && $failed == 1 ]]; then
    echo "Not started." >&2
    exit 1
fi

if version=$("$openplayd" --version 2>&1); then
    ok "$version runs here"
else
    bad "cannot run $openplayd: $version"
fi

# An SSH login has no WAYLAND_DISPLAY, so look for the session's socket.
if [[ -z ${WAYLAND_DISPLAY:-} ]]; then
    for socket in "$XDG_RUNTIME_DIR"/wayland-*; do
        [[ -S $socket ]] && WAYLAND_DISPLAY=${socket##*/} && break
    done
fi
export WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-wayland-0}
# SDL, which ffplay draws with, otherwise tries X11 first.
export SDL_VIDEODRIVER=wayland
if [[ ! -S $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY && ! -S $WAYLAND_DISPLAY ]]; then
    bad "no Wayland session for $(id -un) in $XDG_RUNTIME_DIR"
elif command -v wlr-randr >/dev/null && ! timeout 5 wlr-randr >/dev/null 2>&1; then
    bad "the Wayland session $WAYLAND_DISPLAY does not answer"
else
    ok "Wayland session $WAYLAND_DISPLAY"
fi

memory=$(awk '$1 == "MemAvailable:" { print int($2 / 1024) }' /proc/meminfo)
if ((${memory:-0} < min_memory)); then
    bad "only ${memory:-0} MB of memory is available, and mirroring needs $min_memory MB"
else
    ok "$memory MB of memory is available (at least $min_memory MB needed)"
fi

if ! command -v ffplay >/dev/null; then
    bad "ffplay is missing: sudo apt install ffmpeg"
elif [[ ${#direct[@]} != 0 ]] && ! command -v ffmpeg >/dev/null; then
    bad "ffmpeg is missing: sudo apt install ffmpeg"
else
    # Opens the output with a moment of silence, as openplayd does when it starts.
    unset SDL_AUDIO_DEVICE_NAME
    [[ -n $output ]] && export SDL_AUDIO_DEVICE_NAME=$output
    if report=$(head -c 4000 /dev/zero | timeout 10 ffplay -hide_banner -loglevel error -nodisp \
        -autoexit -f s16le -ar 44100 -i - 2>&1) && [[ $report != *"audio open failed"* ]]; then
        ok "ffplay opens the sound output: ${output:-default}"
    else
        bad "ffplay cannot open the sound output: ${output:-default}. List names with: pactl list sinks | grep Description"
    fi
    unset SDL_AUDIO_DEVICE_NAME
fi

if ! command -v ip >/dev/null || ! command -v ss >/dev/null; then
    bad "ip or ss is missing: sudo apt install iproute2"
else
    # Asks the routing table only. Nothing is sent to this documentation address.
    if [[ -z $address ]]; then
        address=$(ip -4 -o route get 192.0.2.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p')
    fi
    interface=$(ip -4 -o address show up scope global |
        awk -v a="$address" '{ split($4, b, "/"); if (b[1] == a) print $2 }')
    if [[ -n $address && -n $interface ]]; then
        ok "LAN address $address on $interface (set ADDRESS to use another)"
    else
        bad "no LAN address found${address:+ matching $address}. Set ADDRESS to one from: ip -br -4 address"
    fi
    if [[ ! $port =~ ^[1-9][0-9]{0,4}$ ]] || ((port > 65535)); then
        bad "PORT must be from 1 to 65535"
    elif ! listeners=$(ss -Hltn "sport = :$port"); then
        bad "cannot check port $port"
    elif [[ -n $listeners ]]; then
        bad "TCP port $port is in use. Stop what uses it or set PORT"
    else
        ok "TCP port $port is free"
    fi
fi

if [[ $failed == 1 ]]; then
    echo "Not ready." >&2
    exit 1
fi
if [[ $mode == check ]]; then
    echo "Checks passed. Nothing was started."
    exit 0
fi

# It may have started during the checks above.
check_uxplay
[[ $failed == 0 ]] || { echo "Not started." >&2; exit 1; }
echo "Choose 'openplayd' on the sender, then type the PIN shown below. Press Ctrl+C to stop."
# The ffplay in this folder fills the screen, then becomes the real one.
export PATH=$folder/bin:$PATH OPENPLAYD_TRIAL=$folder
exec "$openplayd" --mirror --bind "$address:$port" "${direct[@]}" --sound ${output:+"$output"}
