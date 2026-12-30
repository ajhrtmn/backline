// Backline — application entry point.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Usage:
//   Backline [path/to/Song.backline]   open a project folder at launch
//   Backline --fresh                   start without reopening the last session
//   Backline --safe                    no plugins, the standard device and window
//                                      (or hold Shift while it starts)
//   Backline --smoke-test              play, stop, record and edit through the
//                                      window, round-trip a project through
//                                      disk, then quit (0 = pass). CI.

#include "BacklineApplication.h"

START_JUCE_APPLICATION (bl::BacklineApplication)
