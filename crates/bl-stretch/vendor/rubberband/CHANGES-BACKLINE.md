# What Backline changed here

Rubber Band Library 4.0.0, commit 1d95888, GPL-2.0-or-later. Everything is as
released, except this, in `src/finer/R3Stretcher.cpp` and `.h` (December 2026):

**The finer engine follows the key-frame map at every step.** As released it
looked at the map once per `process()` call, set one speed until the next key
frame, and never made up for having passed a key frame late, so a hit could
land several milliseconds off. Now `followKeyFrameMap` picks each hop so that
the next window's centre lands where the map puts it, counted from where this
one really is; it also counts resampled input as input, so a map works
together with a pitch change. Only offline mode with a map is touched.

Moving to a newer version: copy it over, then make this change again (look for
"Backline" in those two files). `tests/sound.rs` says if it's still needed.
