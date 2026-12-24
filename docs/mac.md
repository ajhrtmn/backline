# Backline on a Mac

How to get, build and test Backline on a Mac, written for the 2018 Intel Mac
mini, one of the two reference machines (`plan.md`). CI builds the same way on
macOS 15, Intel and Apple silicon, but its Macs have no sound card, no plugins
and (Intel) no usable OpenGL. What only a real Mac can show is at the end.

## Once

1. Xcode from the App Store, opened once so it installs its parts, or only the
   command line tools:

   ```
   xcode-select --install
   ```

2. [Homebrew](https://brew.sh), then the build tools:

   ```
   brew install cmake ninja
   ```

   Not `ccache` on an Intel Mac: Homebrew builds it from source there, for
   hours.

3. [Rust](https://rustup.rs) (stable, 1.85 or newer).

4. Backline itself. JUCE's submodule has an SSH address; the first line lets
   git fetch it without a key:

   ```
   git config --global url."https://github.com/".insteadOf "git@github.com:"
   git clone https://github.com/ajhrtmn/backline.git ~/backline
   cd ~/backline
   git submodule update --init --recursive --depth 1
   ```

## Build and open

```
cmake -S . -B build-release -G Ninja -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build-release --parallel 4
open build-release/app/Backline_artefacts/RelWithDebInfo/Backline.app
```

With 8 GB of memory use `--parallel 2`: some of the effects' sources are big.
macOS asks once whether Backline may use the microphone; that's for every
input, an audio interface's too.

Later, to get what's new:

```
git pull
git submodule update --init --recursive --depth 1
cmake --build build-release --parallel 4
```

## Test

Each line by itself, with nothing else running for the budgets. No
`BL_PERF_SLACK`: this is a reference machine, so the budgets are the real ones.

```
cargo test --workspace
build-release/tests/cpp/BacklineTests
cargo test --release -p bl-model -p bl-project -p bl-record -p bl-edit -p bl-library -p bl-dsp -p bl-canvas -p bl-stretch --test perf --no-fail-fast -- --ignored --nocapture --test-threads=1 2>&1 | tee ~/backline-budgets.txt
BL_BUDGET=1 build-release/tests/cpp/BacklineTests --only budget 2>&1 | tee ~/backline-engine.txt
BL_SCREENSHOT_DIR=~/backline-pictures scripts/smoke.sh build-release/app/Backline_artefacts/RelWithDebInfo/Backline.app/Contents/MacOS/Backline
```

A budget that fails here is worth more than one that passes on CI: keep the
two text files.

## What only a real Mac can show

- The window draws, scrolls and zooms smoothly (OpenGL).
- Sound through a real interface at 64, 128 and 256 samples, playing and
  recording.
- File ▸ Plugins… finds your AU and VST3 plugins; their windows open, and a
  song with them opens again as it was.
- Unplugging the interface while it plays, and closing the lid or sleeping.
- A song brought over from another computer. Copy the whole `.backline`
  folder: its sounds are in it.

If something goes wrong, the logs are in `~/Library/Backline/Logs`.
