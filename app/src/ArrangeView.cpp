// SPDX-License-Identifier: GPL-3.0-or-later
#include "ArrangeView.h"

namespace bl
{

using namespace tokens;

ArrangeView::ArrangeView()
{
    setOpaque (true);
}

void ArrangeView::setProject (const Project& p)
{
    auto previous = getCollapsedNodeIds();
    nodes.clear();
    for (auto& n : p.nodes()) nodes.push_back (n);
    clips.clear();
    for (auto& c : p.clips()) clips.push_back (c);
    // Keep stacks collapsed across rebinds (undo, import, recovery) by id.
    auto wasCollapsed = previous;
    wasCollapsed.addArray (pendingCollapsed);
    pendingCollapsed.clear();
    collapsed.assign (nodes.size(), false);
    for (size_t i = 0; i < nodes.size(); ++i)
        collapsed[i] = wasCollapsed.contains (toJuce (nodes[i].id));
    sampleRate = p.sample_rate();
    const auto starts = p.bar_starts (3600.0);
    bars.assign (starts.begin(), starts.end());
    repaint();
}

bool ArrangeView::isHidden (size_t index) const
{
    for (auto p = nodes[index].parent; p >= 0; p = nodes[(size_t) p].parent)
        if (collapsed[(size_t) p])
            return true;
    return false;
}

std::vector<size_t> ArrangeView::visibleRows() const
{
    std::vector<size_t> out;
    for (size_t i = 0; i < nodes.size(); ++i)
        if (! isHidden (i))
            out.push_back (i);
    return out;
}

int ArrangeView::getNumVisibleRows() const
{
    return (int) visibleRows().size();
}

static bool isStack (const BridgeNode& n)
{
    auto k = std::string (n.kind);
    return k == "summing_stack" || k == "folder_stack";
}

static juce::String kindLabel (const BridgeNode& n)
{
    auto k = std::string (n.kind);
    if (k == "summing_stack")    return "SUM";
    if (k == "folder_stack")     return "FOLDER";
    if (k == "instrument_track") return "INST";
    if (k == "aux_track")        return "AUX";
    if (k == "vca_track")        return "VCA";
    return "AUDIO";
}

void ArrangeView::paint (juce::Graphics& g)
{
    const auto started = juce::Time::getMillisecondCounterHiRes();
    struct ReportFrameTime
    {
        double t0;
        ~ReportFrameTime() { ui_frame_ms ((float) (juce::Time::getMillisecondCounterHiRes() - t0)); }
    } report { started };

    g.fillAll (Theme::colour (color::bg));

    auto area = getLocalBounds();
    paintRuler (g, area.removeFromTop (rulerHeight));

    for (auto i : visibleRows())
    {
        auto row = area.removeFromTop (rowHeight);
        if (row.getY() > getHeight())
            break;
        paintHeader (g, row.removeFromLeft (headerWidth), nodes[i], i);
        paintLane (g, row, i);
    }

    // Header/timeline divider
    g.setColour (Theme::colour (color::line));
    g.fillRect (headerWidth - 1, 0, 1, getHeight());

    // Playhead
    auto x = xForSeconds (playheadSeconds);
    if (x >= headerWidth)
    {
        g.setColour (Theme::colour (color::accent));
        g.fillRect (juce::Rectangle<float> ((float) x - 0.5f, 0.0f, 1.5f, (float) getHeight()));
        juce::Path cap;
        cap.addTriangle ((float) x - 5.0f, 0.0f, (float) x + 5.0f, 0.0f, (float) x, 7.0f);
        g.fillPath (cap);
    }
}

int ArrangeView::xForSeconds (double s) const
{
    return headerWidth + (int) std::lround (s * pixelsPerSecond);
}

void ArrangeView::setPlayheadSeconds (double s)
{
    if (s == playheadSeconds)
        return;
    auto oldX = xForSeconds (playheadSeconds), newX = xForSeconds (s);
    playheadSeconds = s;
    repaint (juce::jmin (oldX, newX) - 6, 0, std::abs (newX - oldX) + 13, getHeight());
}

void ArrangeView::paintRuler (juce::Graphics& g, juce::Rectangle<int> r)
{
    g.setColour (Theme::colour (color::panel));
    g.fillRect (r);
    g.setColour (Theme::colour (color::line));
    g.fillRect (r.removeFromBottom (1));

    g.setFont (Theme::value (Theme::size (1)));
    for (int bar = 0; bar < (int) bars.size(); ++bar)
    {
        auto x = headerWidth + (int) (bars[(size_t) bar] * pixelsPerSecond);
        if (x > getWidth()) break;
        g.setColour (Theme::colour (color::line));
        g.fillRect (x, r.getBottom() - 8, 1, 8);
        g.setColour (Theme::colour (color::muted));
        g.drawText (juce::String (bar + 1), x + 4, r.getY(), 40, r.getHeight(), juce::Justification::centredLeft);
    }
}

/** Where a track's arm button sits in its header (empty for stacks, which hold no clips). */
static juce::Rectangle<int> armButtonArea (juce::Rectangle<int> header, const BridgeNode& n)
{
    if (isStack (n))
        return {};
    auto inner = header.reduced (Theme::space (0), 2).withTrimmedLeft ((int) n.depth * Theme::space (2)).reduced (Theme::space (1), 0);
    inner.removeFromRight (58);
    return inner.removeFromRight (28).withSizeKeepingCentre (20, 20);
}

/** Record arm, shown three ways (BL-ENC-02): a round button with an R, filled
    when armed and outlined when not, in the clip colour. */
static void paintArm (juce::Graphics& g, juce::Rectangle<int> a, bool armed)
{
    auto c = a.toFloat().reduced (0.5f);
    if (armed)
    {
        g.setColour (Theme::colour (color::clip));
        g.fillEllipse (c);
        g.setColour (Theme::colour (color::bg));
    }
    else
    {
        g.setColour (Theme::colour (color::muted));
        g.drawEllipse (c.reduced (0.75f), 1.5f);
    }
    g.setFont (Theme::value (Theme::size (armed ? 2 : 1)));
    g.drawText ("R", a, juce::Justification::centred);
}

void ArrangeView::paintHeader (juce::Graphics& g, juce::Rectangle<int> r, const BridgeNode& n, size_t index)
{

    const auto indent = (int) n.depth * Theme::space (2);
    auto card = r.reduced (Theme::space (0), 2).withTrimmedLeft (indent).toFloat();

    g.setColour (Theme::colour (isStack (n) ? color::raise : color::panel));
    g.fillPath (Theme::corners (card, radius::tile));

    auto inner = card.toNearestInt().reduced (Theme::space (1), 0);

    if (isStack (n))
    {
        auto tri = inner.removeFromLeft (14).toFloat().withSizeKeepingCentre (8, 8);
        juce::Path p;
        if (collapsed[index]) p.addTriangle (tri.getTopLeft(), tri.getBottomLeft(), { tri.getRight(), tri.getCentreY() });
        else                  p.addTriangle (tri.getTopLeft(), tri.getTopRight(), { tri.getCentreX(), tri.getBottom() });
        g.setColour (Theme::colour (color::muted));
        g.fillPath (p);
    }

    auto badge = inner.removeFromRight (58);
    if (! isStack (n))
        inner.removeFromRight (28); // the arm button
    g.setFont (Theme::ui (Theme::size (0), true));
    g.setColour (Theme::colour (std::string (n.kind) == "summing_stack" ? color::signal : color::muted));
    g.drawText (kindLabel (n), badge.removeFromTop (badge.getHeight() / 2), juce::Justification::bottomRight);
    g.setFont (Theme::value (Theme::size (1)));
    g.setColour (Theme::colour (color::muted));
    g.drawText (juce::String (n.fader_db, 1) + " dB", badge, juce::Justification::topRight);

    g.setFont (Theme::ui (Theme::size (3), isStack (n)));
    g.setColour (Theme::colour (n.mute ? color::muted : color::text));
    g.drawText (toJuce (n.name), inner.withTrimmedLeft (4), juce::Justification::centredLeft, true);

    // Last, so the card behind it doesn't cover it.
    if (auto a = armButtonArea (r, n); ! a.isEmpty())
        paintArm (g, a, n.armed);
}

void ArrangeView::paintLane (juce::Graphics& g, juce::Rectangle<int> r, size_t index)
{
    g.setColour (Theme::colour (color::line).withAlpha (0.5f));
    g.fillRect (r.getX(), r.getBottom() - 1, r.getWidth(), 1);

    const auto clipColour = Theme::colour (band::b2);
    for (auto& c : clips)
    {
        if (c.node != index) continue;
        auto x = (float) (r.getX() + (c.start / sampleRate) * pixelsPerSecond);
        auto w = (float) ((c.length / sampleRate) * pixelsPerSecond);
        auto box = juce::Rectangle<float> (x, (float) r.getY() + 3, w, (float) r.getHeight() - 6);
        g.setColour (clipColour.withAlpha (0.25f));
        g.fillRoundedRectangle (box, radius::control);
        g.setColour (clipColour);
        g.drawRoundedRectangle (box, radius::control, 1.0f);
        g.setFont (Theme::ui (Theme::size (0)));
        g.drawText (toJuce (c.asset), box.reduced (6, 2).toNearestInt(), juce::Justification::topLeft, true);
    }
}

juce::StringArray ArrangeView::getCollapsedNodeIds() const
{
    juce::StringArray ids;
    for (size_t i = 0; i < nodes.size() && i < collapsed.size(); ++i)
        if (collapsed[i]) ids.add (toJuce (nodes[i].id));
    return ids;
}

void ArrangeView::setCollapsedNodeIds (const juce::StringArray& ids)
{
    // Applied now if the nodes are here, else on the next setProject.
    if (nodes.empty()) pendingCollapsed = ids; else pendingCollapsed.clear();
    for (size_t i = 0; i < nodes.size(); ++i)
        collapsed[i] = ids.contains (toJuce (nodes[i].id));
    repaint();
}

void ArrangeView::setPixelsPerSecond (double pps)
{
    pixelsPerSecond = juce::jlimit (1.0, 20000.0, pps);
    repaint();
}

int ArrangeView::nodeIndexAt (juce::Point<int> p) const
{
    if (p.y < rulerHeight)
        return -1;
    auto rows = visibleRows();
    auto r = (size_t) ((p.y - rulerHeight) / rowHeight);
    return r < rows.size() ? (int) rows[r] : -1;
}

int64_t ArrangeView::sampleAtX (int x) const
{
    return (int64_t) (juce::jmax (0.0, (x - headerWidth) / pixelsPerSecond) * sampleRate);
}

juce::String ArrangeView::nodeId (int index) const
{
    return juce::isPositiveAndBelow (index, (int) nodes.size()) ? toJuce (nodes[(size_t) index].id) : juce::String();
}

bool ArrangeView::nodeHoldsClips (int index) const
{
    if (! juce::isPositiveAndBelow (index, (int) nodes.size()))
        return false;
    auto k = std::string (nodes[(size_t) index].kind);
    return k == "audio_track" || k == "instrument_track";
}

void ArrangeView::mouseWheelMove (const juce::MouseEvent& e, const juce::MouseWheelDetails& w)
{
    if (! e.mods.isCommandDown())
    {
        Component::mouseWheelMove (e, w); // let the viewport scroll
        return;
    }
    setPixelsPerSecond (pixelsPerSecond * std::pow (2.0, (double) w.deltaY * 2.0));
}

void ArrangeView::mouseDown (const juce::MouseEvent& e)
{
    if (e.y < rulerHeight && e.x >= headerWidth)
    {
        if (onSeek) onSeek (juce::jmax (0.0, (e.x - headerWidth) / pixelsPerSecond));
        return;
    }
    if (e.x >= headerWidth || e.y < rulerHeight)
        return;

    auto rows = visibleRows();
    auto r = (size_t) ((e.y - rulerHeight) / rowHeight);
    if (r < rows.size())
    {
        const auto& n = nodes[rows[r]];
        juce::Rectangle<int> header (0, rulerHeight + (int) r * rowHeight, headerWidth, rowHeight);
        if (armButtonArea (header, n).expanded (2).contains (e.getPosition()))
        {
            if (onArm) onArm ((int) rows[r], ! n.armed);
            return;
        }
    }
    if (r < rows.size() && isStack (nodes[rows[r]]))
    {
        collapsed[rows[r]] = ! collapsed[rows[r]];
        repaint();
    }
}

} // namespace bl
