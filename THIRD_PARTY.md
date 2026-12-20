# Third-party components

Every dependency must be compatible with GPLv3. Add each new one here when you add it. Rust crates are also checked automatically by `cargo deny check licenses` (see `deny.toml`).

| Component | Version | License | Used for | How |
|---|---|---|---|---|
| Tracktion Engine | 3.2.0 | GPLv3 (or commercial) | Edit model, playback, plugin hosting | git submodule `third_party/tracktion_engine` |
| JUCE | 8.0.6 (pinned by Tracktion) | **AGPLv3** (or commercial) | Audio I/O, GUI, plugin formats | submodule of Tracktion Engine |
| Steinberg ASIO SDK | 2.3.5 (Dec 10, 2026) | GPLv3 option of its dual licence | Low-latency audio on Windows (JUCE_ASIO) | sources and headers only in `third_party/asiosdk` (logo artwork and PDFs left out); from steinberg.net/asiosdk, zip sha256 ef5c3d2d6ce0ee83adfd90dad9fc1c77a7e0e82e46218312ff610919503d8da6. One change: on Windows `common/asio.h` declares ASIOInt32 as `long` (same 32 bits) so JUCE 8 compiles against it. ASIO is a trademark of Steinberg Media Technologies GmbH; Backline doesn't use the ASIO name or logo in its own name or branding. |
| Corrosion | 0.6.1 | MIT | Building the Rust crates from CMake | git submodule `third_party/corrosion` |
| Loro | 1.21 | MIT | CRDT project document | crates.io |
| cxx / cxx-build | 1.0.206 | MIT or Apache-2.0 | Rust ↔ C++ bridge | crates.io |
| tracing, tracing-subscriber, tracing-appender | 0.1 / 0.3 / 0.2 | MIT | Logging | crates.io |
| rtrb | 0.4 | MIT or Apache-2.0 | Lock-free audio-thread event ring | crates.io |
| BLAKE3 | 1.8 | CC0-1.0 or Apache-2.0 | Asset content hashes | crates.io |
| serde, serde_json | 1 | MIT or Apache-2.0 | Manifest and snapshots | crates.io |
| thiserror | 2 | MIT or Apache-2.0 | Error types | crates.io |
| Inter | latest (fontsource) | SIL OFL 1.1 | UI font | `design/fonts/` |
| JetBrains Mono | latest (fontsource) | SIL OFL 1.1 | Value font | `design/fonts/` |
| Cinzel | latest (fontsource) | SIL OFL 1.1 | Display font | `design/fonts/` |
| Stripline design system | Dec 2026 | GPLv3 copy, licensed by its author (AJ Hartman) | Tokens, screens, design rules | `design/`, `docs/design/` |

Transitive Rust dependencies, such as Loro's internals, are covered by the `cargo deny` license allowlist. Release builds (M9) will generate a full notices file with `cargo about`.

Dev-only tools, not shipped: Automerge 0.13 (MIT), used only in `spikes/crdt` for ADR-0002, and tempfile (MIT or Apache-2.0).
