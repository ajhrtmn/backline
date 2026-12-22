#!/usr/bin/env bash
# The two libraries at the commits the spike was run with.
set -euo pipefail
cd "$(dirname "$0")"; mkdir -p lib; cd lib
get() { # name url commit
  [ -d "$1" ] && return
  git init -q "$1"; git -C "$1" fetch -q --depth 1 "$2" "$3"; git -C "$1" checkout -q FETCH_HEAD
}
get rubberband https://github.com/breakfastquay/rubberband 1d95888bec3ae0a17c0c4af791810d5a63f6bc35
get signalsmith-stretch https://github.com/Signalsmith-Audio/signalsmith-stretch 88061fd4eda56a2353c5d65c74aa3f4ccf76f9da
get linear https://github.com/Signalsmith-Audio/linear 7bb1c8f36794d6980080ce817c91f8da8fe56a66
