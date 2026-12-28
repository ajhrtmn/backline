// Backline — a tour: the app driven by a file of steps, for pictures of it
// (scripts/showcase.sh). Each line is one step:
//   window <w> <h>    the canvas's size, in points
//   scale <n>         pixels to a point
//   open <folder>     a song
//   say <command>     typed into the command bar
//   run <command>     run on the song, with nothing shown
//   prefs <key>=<v>   the window's own settings (tab=mixer, command=false)
//   point/click <x> <y>, drag <x> <y> <x> <y>, key <name>, wait <ms>
//   hold <x> <y> <x> <y>, drop <x> <y>    a drag in two parts
//   hear <wav>        what the inputs get from now on
//   picture <name>    into BL_SCREENSHOT_DIR
//   time <key>        presses a key and says how long until there's sound
//   level <name>      says how loud the next 300 ms are, and how many hands
//                     are on controls
// SPDX-License-Identifier: GPL-3.0-or-later
#include "BacklineApplication.h"
#include "SmokeTest.h"

namespace bl
{

void SmokeTest::mouse (juce::Point<float> at, Press press)
{
    auto* view = app.canvasWindow->view;
    const auto now = juce::Time::getCurrentTime();
    const auto event = [&] (juce::ModifierKeys mods)
    {
        return juce::MouseEvent (juce::Desktop::getInstance().getMainMouseSource(), at, mods, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, view, view, now, at, now, 1, false);
    };
    const auto left = event (juce::ModifierKeys::leftButtonModifier);
    if (press == Press::held)
        return view->mouseDrag (left);
    view->mouseMove (event ({}));
    if (press == Press::down || press == Press::click)
        view->mouseDown (left);
    if (press == Press::up || press == Press::click)
        view->mouseUp (left);
}

void SmokeTest::addTour (const juce::File& file)
{
    auto* view = app.canvasWindow->view;
    juce::StringArray lines;
    file.readLines (lines);
    step ("the window draws", {}, [view] { return view->getStats().painted >= 3; });
    for (const auto& line : lines)
    {
        const auto what = line.trim().upToFirstOccurrenceOf (" ", false, false), rest = line.trim().fromFirstOccurrenceOf (" ", false, false).trim();
        const auto x = rest.upToFirstOccurrenceOf (" ", false, false).getFloatValue(), y = rest.fromFirstOccurrenceOf (" ", false, false).getFloatValue();
        if (what.isEmpty() || what.startsWith ("#"))
            continue;
        if (what == "window")
            step (line, [view, x, y] { view->setSize ((int) x, (int) y); }, {});
        else if (what == "scale")
            step (line, [x] { juce::Desktop::getInstance().setGlobalScaleFactor (x); }, {});
        else if (what == "open")
            step (line, [this, rest] { app.openProjectAt (juce::File (rest)); }, [this, view] { return app.project->is_on_disk() && view->getStats().songNodes == app.project->nodes().size(); });
        else if (what == "say")
            type (rest);
        else if (what == "run")
            step (line, [this, rest]
            {
                try { app.project->run_command (toRust (rest), juce::Time::currentTimeMillis()); app.rebind(); }
                catch (const std::exception& e) { failures.add (rest + ": " + e.what()); }
            }, {});
        else if (what == "prefs")
            step (line, [view, rest] { view->gui().apply_prefs (toRust (rest + "\n")); }, {});
        else if (what == "point" || what == "click")
            step (line, [this, x, y, what] { mouse ({ x, y }, what == "click" ? Press::click : Press::none); }, {});
        else if (what == "drag" || what == "hold")
        {
            const auto n = juce::StringArray::fromTokens (rest, " ", {});
            const juce::Point<float> from (n[0].getFloatValue(), n[1].getFloatValue()), to (n[2].getFloatValue(), n[3].getFloatValue());
            step (line, [this, from] { mouse (from, Press::down); }, {});
            step (line, [this, from, to] { mouse ((from + to) / 2.0f, Press::held); }, {});
            step (line, [this, to] { mouse (to, Press::held); }, {});
            if (what == "drag")
                step (line, [this, to] { mouse (to, Press::up); }, {});
        }
        else if (what == "drop")
            step (line, [this, x, y] { mouse ({ x, y }, Press::up); }, {});
        else if (what == "key")
            step (line, [view, rest]
            {
                const auto k = juce::KeyPress::createFromDescription (rest);
                view->keyPressed (juce::KeyPress (k.getKeyCode(), k.getModifiers(), rest.length() == 1 ? rest[0] : 0));
            }, {});
        else if (what == "wait")
            step (line, {}, [this, x] { return juce::Time::getMillisecondCounterHiRes() - since > juce::jmin (9000.0f, x); });
        else if (what == "hear")
            step (line, [this, rest]
            {
                juce::WavAudioFormat wav;
                std::unique_ptr<juce::AudioFormatReader> r (wav.createReaderFor (juce::File (rest).createInputStream().release(), true));
                if (r == nullptr)
                    return failures.add ("couldn't read " + rest);
                auto b = std::make_shared<juce::AudioBuffer<float>> (1, (int) r->lengthInSamples);
                r->read (b.get(), 0, b->getNumSamples(), 0, true, false);
                const juce::ScopedLock lock (playing);
                played = b;
            }, {});
        else if (what == "time")
        {
            step (line, [this, view, rest]
            {
                view->isKeyDown = [] (int) { return true; }; // until it sounds
                soundedAt = 0.0;
                pressedAt = juce::Time::getMillisecondCounterHiRes();
                view->keyPressed (juce::KeyPress ((int) rest[0], {}, rest[0]));
            }, [this] { return soundedAt.load() > 0.0; });
            step (line, [this, view, rest] { view->isKeyDown = [] (int) { return false; }; std::cout << "level " << rest << " sounds after " << juce::roundToInt (soundedAt.load() - pressedAt) << " ms" << std::endl; }, {});
        }
        else if (what == "level")
        {
            step (line, {}, [this] { return juce::Time::getMillisecondCounterHiRes() - since > 250.0; });
            step (line, [this] { loudest = 0.0f; }, [this] { return juce::Time::getMillisecondCounterHiRes() - since > 300.0; });
            step (line, [this, rest]
            {
                std::cout << "level " << rest << ": " << juce::Decibels::toString (juce::Decibels::gainToDecibels (loudest.load())) << ", "
                          << app.project->hands_on() << " hands" << std::endl;
            }, {});
        }
        else if (what == "picture")
            picture (rest);
        else
            failures.add ("a tour has no step \"" + what + "\"");
    }
}

} // namespace bl
