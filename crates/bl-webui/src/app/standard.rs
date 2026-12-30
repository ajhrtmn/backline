//! The standard view (alpha piece 4): the window put back as it's made, for
//! when it's lost its shape and nobody knows which button did it. Only the
//! window: the song isn't touched. What people chose with care (theme, keys,
//! grid, what headers show, levels) stays, and one command goes back.

use super::{App, Panes, View};

/// What of the preferences the standard view decides. The rest stays.
const DECIDES: &[&str] = &[
    "left",
    "right",
    "command",
    "row_height",
    "tempo_row",
    "section_row",
    "keep_fitting",
    "follow",
    "browser_width",
    "folded",
    "take_lanes",
    "auto_lanes",
    "header_width",
    "header_fit",
    "tall",
    "lane_height",
];

/// As many earlier views as are kept to go back to.
const EARLIER: usize = 8;

/// The same to look at. While headers decide how high tracks are, the height
/// they came to is no choice of anybody's.
fn same(a: &str, b: &str) -> bool {
    let fits = |s: &str| s.lines().any(|l| l == "header_fit=true");
    let both = fits(a) && fits(b);
    let counts = |l: &&str| !(both && l.starts_with("row_height="));
    a.lines().filter(counts).eq(b.lines().filter(counts))
}

fn decides(line: &str) -> bool {
    line.split_once('=')
        .is_some_and(|(k, _)| DECIDES.contains(&k) || k.starts_with("height."))
}

impl App {
    /// All it changes, as `apply_prefs` reads it.
    fn shape(&self) -> String {
        let place = self.place();
        let place = place.lines().filter(|l| !l.starts_with("cursor="));
        let prefs = self.prefs();
        let kept = prefs.lines().filter(|l| decides(l)).chain(place);
        let kept: String = kept.flat_map(|l| [l, "\n"]).collect();
        format!("{kept}show_hidden={}\n", self.edit.show_hidden)
    }

    pub(super) fn standard_view(&mut self, on: bool) -> (String, bool) {
        if on {
            let was = self.shape();
            self.before_standard.push(was);
            if self.before_standard.len() > EARLIER {
                self.before_standard.remove(0);
            }
            self.as_made();
            self.edit.fitted = false;
            return (
                "the window is as it's made: view.standard back undoes it".into(),
                false,
            );
        }
        // One that looks the same was only the button pressed twice.
        let now = self.shape();
        let was = loop {
            match self.before_standard.pop() {
                None => return ("there's no earlier view to go back to".into(), true),
                Some(was) if same(&was, &now) => {}
                Some(was) => break was,
            }
        };
        self.as_made();
        self.edit.fitted = true;
        self.edit.show_hidden = was.lines().any(|l| l == "show_hidden=true");
        self.apply_prefs(&was);
        ("the window is as it was".into(), false)
    }

    fn as_made(&mut self) {
        let new = crate::edit::EditState::default();
        self.panes = Panes::default();
        self.tab = View::Tracks;
        self.transport.follow = true;
        self.browser.width = crate::browser::Browser::default().width;
        let e = &mut self.edit;
        e.reset_heights();
        e.heads.width = new.heads.width;
        e.tempo_row.shown = new.tempo_row.shown;
        e.section_row.shown = new.section_row.shown;
        e.show_hidden = new.show_hidden;
        e.folded = new.folded;
        e.take_lanes.open.clear();
        e.auto.open.clear();
        e.scroll_y = new.scroll_y;
    }
}

#[cfg(test)]
impl App {
    pub(super) fn shape_for_tests(&self) -> String {
        self.shape()
    }
}
