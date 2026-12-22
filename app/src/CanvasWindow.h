// Backline — the app's window: the canvas (ADR-0005) under the system's
// title bar and menus.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineLookAndFeel.h"
#include "CanvasComponent.h"

namespace bl
{

class CanvasWindow : public juce::DocumentWindow
{
public:
    explicit CanvasWindow (Project& project)
        : DocumentWindow ("Backline", Theme::colour (tokens::color::bg), DocumentWindow::allButtons)
    {
        view = new CanvasComponent (project);
        view->setSize (1280, 800);
        setUsingNativeTitleBar (true);
        setContentOwned (view, true);
        setResizable (true, false);
        // The canvas lays itself out at any size; below this there's no
        // room for a title bar's buttons.
        setResizeLimits (320, 240, 32768, 32768);
        // A screen smaller than the usual size gets a window that fits it.
        auto size = juce::Rectangle<int> (1280, 800);
        if (auto* d = juce::Desktop::getInstance().getDisplays().getPrimaryDisplay())
            size = size.constrainedWithin (d->userArea.withZeroOrigin().reduced (24));
        centreWithSize (juce::jmax (320, size.getWidth()), juce::jmax (240, size.getHeight()));
        setVisible (true);
        // In front, so macOS doesn't treat it as hidden and pause its drawing.
        toFront (true);
        view->grabKeyboardFocus();
    }

    ~CanvasWindow() override { useMenus (nullptr); }

    /** The menu bar: the system's own on a Mac, else under the title. */
    void useMenus (juce::MenuBarModel* menus)
    {
       #if JUCE_MAC
        juce::MenuBarModel::setMacMainMenu (menus);
       #else
        setMenuBar (menus);
       #endif
    }

    void closeButtonPressed() override { juce::JUCEApplication::getInstance()->systemRequestedQuit(); }

    CanvasComponent* view = nullptr; // owned by the window
};

} // namespace bl
