// Backline — application entry point.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Usage:
//   Backline [path/to/Song.backline]   open a project folder at launch
//   Backline --fresh                   start without reopening the last session
//   Backline --classic                 the old window instead of the canvas
//                                      (until M6 closes)
//   Backline --smoke-test              play, stop, record and edit through the
//                                      window, round-trip a project through
//                                      disk, then quit (0 = pass). CI. With
//                                      --classic, the old window's checks.

#include "BacklineApplication.h"

START_JUCE_APPLICATION (bl::BacklineApplication)
