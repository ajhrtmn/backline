#!/usr/bin/env bash
# Pictures of the real app with a full song in it, for sharing.
#   scripts/showcase.sh <folder for the pictures> [tour files]
# Makes the song, its sounds and a home of its own in a temporary folder, so
# nothing of yours is in the pictures. Needs xvfb-run, python3, a built app.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(realpath -m "$1")
shift
tours=("$@")
[ $# -gt 0 ] || tours=(scripts/showcase/tour-*.txt)
app=${APP:-build/app/Backline_artefacts/Debug/Backline}
work=$(mktemp -d -t showcase.XXXXXX)
trap 'rm -r -- "$work"' EXIT
mkdir -p "$out"
python3 scripts/showcase/make.py "$work"
cargo build -q -p backline-cli
song="$work/Northern Lights.backline"
target/debug/backline new "$song" --title "Northern Lights" >/dev/null
target/debug/backline script "$song" "$work/song.txt" | tail -1
# Each tour has a copy of the song and a home of its own, so they run at once.
shoot() {
    local tour=$1 own="$work/$(basename "$1" .txt)" status=0
    mkdir -p "$own/home"
    cp -r "$song" "$work/loops" "$work/input.wav" "$work/loud.wav" "$own/"
    sed "s#@#$own#g" "$tour" >"$own/tour.txt"
    # Drawn without a graphics card: two threads, to leave the audio its own.
    LP_NUM_THREADS=2 HOME="$own/home" BL_TOUR="$own/tour.txt" BL_SCREENSHOT_DIR="$out" timeout 180 \
        xvfb-run -a -s "-screen 0 4600x2300x24" "$app" --smoke-test >"$own/said.txt" 2>&1 || status=$?
    grep -E "^(smoke test|canvas):" "$own/said.txt" || tail -20 "$own/said.txt"
    grep -hE " WARN | transport: " "$own"/home/.config/Backline/Logs/*.log | cut -d' ' -f3- || true
    return "$status"
}
jobs=()
for tour in "${tours[@]}"; do
    shoot "$tour" &
    jobs+=($!)
done
failed=0
for job in "${jobs[@]}"; do wait "$job" || failed=1; done
exit "$failed"
