//! How a track's header is laid out (docs/milestones/M6b-ux.md, "it asks to
//! be touched"): which parts it has is yours, in your order, and they go
//! where there's room. Wide lies flat; as it gets narrower parts go under
//! each other and the track grows taller ([`flow`]). Only a header that's too
//! small for them says "more" ([`arrange`]): lists get shorter first, then as
//! little as possible is folded away.
//!
//! One layout serves all tracks of a height, so parts line up down the page.
//! Nothing is drawn in here.

/// Something a header can have. The name is always there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    Name,
    Switches,
    Level,
    Pan,
    Inserts,
    Sends,
    Routes,
}

impl Part {
    pub const ALL: [Part; 7] = [
        Part::Name,
        Part::Switches,
        Part::Level,
        Part::Pan,
        Part::Inserts,
        Part::Sends,
        Part::Routes,
    ];

    /// What a command calls it.
    pub fn as_str(self) -> &'static str {
        match self {
            Part::Name => "name",
            Part::Switches => "switches",
            Part::Level => "level",
            Part::Pan => "pan",
            Part::Inserts => "inserts",
            Part::Sends => "sends",
            Part::Routes => "io",
        }
    }

    /// What it's called on screen.
    pub fn name(self) -> &'static str {
        match self {
            Part::Name => "Name",
            Part::Switches => "Record, mute, solo",
            Part::Level => "Level",
            Part::Pan => "Pan",
            Part::Inserts => "Inserts",
            Part::Sends => "Sends",
            Part::Routes => "In and out",
        }
    }

    pub fn parse(s: &str) -> Option<Part> {
        let named = |p: &Part| p.as_str().eq_ignore_ascii_case(s.trim());
        Part::ALL.into_iter().find(named)
    }

    fn is_list(self) -> bool {
        matches!(self, Part::Inserts | Part::Sends | Part::Routes)
    }

    /// Small enough to share a line with another of these.
    fn is_small(self) -> bool {
        matches!(self, Part::Switches | Part::Level | Part::Pan)
    }

    /// The least it takes across.
    pub fn width(self) -> f32 {
        match self {
            Part::Name => 118.0,
            Part::Switches => 112.0,
            Part::Level => 116.0,
            Part::Pan => 34.0,
            Part::Inserts | Part::Sends | Part::Routes => 112.0,
        }
    }

    /// The height of one that isn't a list.
    fn height(self) -> f32 {
        match self {
            Part::Name => 20.0,
            Part::Pan => 28.0,
            _ => 26.0,
        }
    }

    /// How much it's missed when it's folded away.
    fn missed(self) -> u32 {
        match self {
            Part::Name => 1 << 20,
            Part::Routes => 2,
            Part::Pan => 3,
            Part::Sends => 4,
            Part::Inserts => 8,
            Part::Level => 16,
            Part::Switches => 32,
        }
    }
}

/// The ready-made sets, by the name a command and a menu use.
pub const SETS: [(&str, &str, &[Part]); 3] = [
    ("clean", "Clean", &[Part::Name, Part::Switches, Part::Level]),
    (
        "mix",
        "Mix as you go",
        &[
            Part::Name,
            Part::Switches,
            Part::Level,
            Part::Pan,
            Part::Inserts,
            Part::Sends,
        ],
    ),
    (
        "studio",
        "Studio",
        &[
            Part::Name,
            Part::Switches,
            Part::Routes,
            Part::Inserts,
            Part::Sends,
            Part::Level,
            Part::Pan,
        ],
    ),
];

/// These parts, each once, the name among them: first if nobody said where.
pub fn whole(parts: &[Part]) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::with_capacity(Part::ALL.len());
    for p in parts {
        if !out.contains(p) {
            out.push(*p);
        }
    }
    if !out.contains(&Part::Name) {
        out.insert(0, Part::Name);
    }
    out
}

/// Where a part that's held goes, among parts at these places (as they're
/// drawn, columns from the left): before how many of the others. The nearest
/// one says: in its upper or left half before it, else after it.
pub fn spot(others: &[egui::Rect], at: egui::Pos2) -> usize {
    let far = |r: &egui::Rect| r.distance_sq_to_pos(at);
    let near = (0..others.len()).min_by(|a, b| far(&others[*a]).total_cmp(&far(&others[*b])));
    let Some(k) = near else { return 0 };
    let r = others[k];
    // Beside it, left or right says; over or under it, up or down.
    let after = if (r.top()..=r.bottom()).contains(&at.y) && !(r.left()..=r.right()).contains(&at.x)
    {
        at.x > r.center().x
    } else {
        at.y > r.center().y
    };
    k + usize::from(after)
}

/// The parts with `held` before the `to`th of the others, or (none) taken
/// off. The name can't be.
pub fn moved(parts: &[Part], held: Part, to: Option<usize>) -> Vec<Part> {
    let mut out: Vec<Part> = parts.iter().copied().filter(|p| *p != held).collect();
    match to {
        Some(to) => out.insert(to.min(out.len()), held),
        None if held == Part::Name => return parts.to_vec(),
        None => {}
    }
    out
}

/// The most any track has in each list: they share one layout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Counts {
    pub inserts: usize,
    pub sends: usize,
}

impl Counts {
    /// Rows a list has use for: what's in it, and one to add another.
    fn rows(self, p: Part) -> usize {
        match p {
            Part::Inserts => self.inserts + 1,
            Part::Sends => self.sends + 1,
            _ => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    pub part: Part,
    /// Rows of a list; one row only counts what's in it. 0: not a list.
    pub rows: usize,
}

/// Parts beside each other.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub cells: Vec<Cell>,
    pub height: f32,
    width: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub lines: Vec<Line>,
    pub width: f32,
    /// The height of a list's row, in this column.
    pub row: f32,
    height: f32,
}

/// Where everything is in a header, column by column.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    pub columns: Vec<Column>,
    /// What there's no room for, the least missed first.
    pub folded: Vec<Part>,
}

/// Between the lines of a column, and between columns.
pub const GAP: f32 = 4.0;
pub const BETWEEN: f32 = 12.0;
/// The track's colour on the left with a gap, and the right edge.
pub const LEFT: f32 = 16.0;
const RIGHT: f32 = 8.0;
/// Above and below.
pub const TOP: f32 = 5.0;
/// A list's row with the gap under it.
const ROW: f32 = 24.0;
const ROW_GAP: f32 = 2.0;
/// How much higher rows and lines get where there's room to spare.
const STRETCH: f32 = 8.0;
/// Two small parts beside each other take this much, at least.
const BESIDE: f32 = 158.0;
/// As high as a track gets by itself, and as low.
pub const TALLEST: f32 = 250.0;
pub const LOWEST: f32 = 38.0;

fn pack(
    parts: &[Part],
    height: f32,
    most: usize,
    counts: Counts,
    beside: bool,
) -> Option<Vec<Column>> {
    let room = height - 2.0 * TOP;
    let mut columns: Vec<Column> = Vec::new();
    for &part in parts {
        let rows = match part.is_list() {
            true => counts.rows(part).min(most).max(1),
            false => 0,
        };
        let cell = Cell { part, rows };
        let (w, h) = match rows {
            0 => (part.width(), part.height()),
            n => (part.width(), n as f32 * ROW - ROW_GAP),
        };
        if h > room {
            return None;
        }
        if let Some(c) = columns.last_mut() {
            let widest = if beside { c.width.max(BESIDE) } else { c.width };
            if let Some(l) = c.lines.last_mut() {
                let wide = l.width + 8.0 + w;
                let grown = (h - l.height).max(0.0);
                let fits = wide <= widest && c.height + grown <= room;
                if part.is_small() && l.cells[0].part.is_small() && fits {
                    l.cells.push(cell);
                    l.height += grown;
                    l.width = wide;
                    c.height += grown;
                    c.width = c.width.max(wide);
                    continue;
                }
            }
            if c.height + GAP + h <= room {
                c.height += GAP + h;
                c.width = c.width.max(w);
                c.lines.push(Line {
                    cells: vec![cell],
                    height: h,
                    width: w,
                });
                continue;
            }
            // A knob by itself at the top of a column belongs to nothing.
            if part == Part::Pan {
                return None;
            }
        }
        columns.push(Column {
            lines: vec![Line {
                cells: vec![cell],
                height: h,
                width: w,
            }],
            width: w,
            row: ROW - ROW_GAP,
            height: h,
        });
    }
    Some(columns)
}

fn needs(columns: &[Column]) -> f32 {
    let between = BETWEEN * columns.len().saturating_sub(1) as f32;
    LEFT + columns.iter().map(|c| c.width).sum::<f32>() + between + RIGHT
}

/// Filled out to the width and the height there is.
fn filled(mut columns: Vec<Column>, width: f32, height: f32) -> Vec<Column> {
    let spare = (width - needs(&columns)).max(0.0);
    let takes = |c: &Column| {
        let mut cells = c.lines.iter().flat_map(|l| &l.cells);
        cells.any(|x| x.rows > 0 || x.part == Part::Level)
    };
    let takers = columns.iter().filter(|c| takes(c)).count();
    for c in &mut columns {
        if takes(c) {
            c.width += (spare / takers as f32).floor();
        }
        let over = (height - 2.0 * TOP - c.height).max(0.0);
        let rows: usize = c.lines.iter().map(|l| l.cells[0].rows).sum();
        let many = if rows > 0 { rows } else { c.lines.len() };
        let more = (over / many.max(1) as f32).floor().min(STRETCH);
        if rows > 0 {
            c.row += more;
        }
        for l in &mut c.lines {
            l.height += more * if rows > 0 { l.cells[0].rows } else { 1 } as f32;
        }
    }
    columns
}

fn all_of(
    parts: &[Part],
    width: f32,
    height: f32,
    counts: Counts,
    least: usize,
) -> Option<Vec<Column>> {
    let most = counts.inserts.max(counts.sends).max(1) + 1;
    (least..=most).rev().find_map(|most| {
        [true, false].into_iter().find_map(|beside| {
            let columns = pack(parts, height, most, counts, beside)?;
            (needs(&columns) <= width).then(|| filled(columns, width, height))
        })
    })
}

/// What fits a header of this size. `parts` as [`whole`] gives them.
pub fn arrange(parts: &[Part], width: f32, height: f32, counts: Counts) -> Layout {
    let can: Vec<Part> = parts.iter().copied().filter(|p| *p != Part::Name).collect();
    let mut ways: Vec<(u32, u32)> = (0..1u32 << can.len())
        .map(|fold| {
            let gone = can.iter().enumerate().filter(|(k, _)| fold >> k & 1 == 1);
            (gone.map(|(_, p)| p.missed()).sum(), fold)
        })
        .collect();
    ways.sort_unstable();
    let folds = |fold: u32, p: Part| {
        let at = can.iter().position(|c| *c == p);
        at.is_some_and(|k| fold >> k & 1 == 1)
    };
    let least_missed = |mut gone: Vec<Part>| {
        gone.sort_by_key(|p| p.missed());
        gone
    };
    for (_, fold) in ways {
        let stay: Vec<Part> = parts.iter().copied().filter(|p| !folds(fold, *p)).collect();
        if let Some(columns) = all_of(&stay, width, height, counts, 1) {
            let gone = can.iter().copied().filter(|p| folds(fold, *p)).collect();
            return Layout {
                columns,
                folded: least_missed(gone),
            };
        }
    }
    // Not even the name fits: as much of it as there's room for.
    let height = height.max(1.0);
    let line = Line {
        cells: vec![Cell {
            part: Part::Name,
            rows: 0,
        }],
        height,
        width: 0.0,
    };
    Layout {
        columns: vec![Column {
            lines: vec![line],
            width: (width - LEFT - RIGHT).max(0.0),
            row: ROW - ROW_GAP,
            height,
        }],
        folded: least_missed(can),
    }
}

/// How high a track is by itself with a header this wide: as low as it can be
/// with every part there, and lists of two rows or more.
pub fn flow(parts: &[Part], width: f32, counts: Counts) -> f32 {
    let mut height = LOWEST;
    while height < TALLEST {
        if all_of(parts, width, height, counts, 2).is_some() {
            return height;
        }
        height += 2.0;
    }
    TALLEST
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const FOUR: Counts = Counts {
        inserts: 4,
        sends: 2,
    };

    fn mix() -> Vec<Part> {
        SETS[1].2.to_vec()
    }

    /// "name/switches | level+pan", with the rows of lists, and what's folded.
    fn said(l: &Layout) -> String {
        let cell = |c: &Cell| match c.rows {
            0 => c.part.as_str().to_owned(),
            n => format!("{}{n}", c.part.as_str()),
        };
        let line = |l: &Line| l.cells.iter().map(cell).collect::<Vec<_>>().join("+");
        let column = |c: &Column| c.lines.iter().map(line).collect::<Vec<_>>().join("/");
        let all: Vec<_> = l.columns.iter().map(column).collect();
        let gone: Vec<_> = l.folded.iter().map(|p| p.as_str()).collect();
        let gone = if gone.is_empty() {
            String::new()
        } else {
            format!(" -{}", gone.join(","))
        };
        all.join(" | ") + &gone
    }

    fn by_itself(width: f32) -> (f32, String) {
        let h = flow(&mix(), width, FOUR);
        (h, said(&arrange(&mix(), width, h, FOUR)))
    }

    #[test]
    fn wide_lies_flat_and_narrow_stacks_up_and_grows_taller() {
        let (flat, how) = by_itself(700.0);
        assert!(flat <= 60.0, "{flat}: {how}");
        assert_eq!(how, "name | switches | level+pan | inserts2 | sends2");
        let (middle, how) = by_itself(340.0);
        assert_eq!(how, "name/switches/level+pan | inserts2/sends2");
        let (tall, how) = by_itself(145.0);
        assert_eq!(how, "name/switches/level/pan/inserts2/sends2");
        assert!(flat < middle && middle < tall && tall <= TALLEST);
    }

    #[test]
    fn too_small_says_more_and_folds_the_least_missed_first() {
        let at = |w, h| said(&arrange(&mix(), w, h, FOUR));
        // A height set by hand: lists get shorter, then only count.
        assert_eq!(
            at(480.0, 112.0),
            "name/switches/level+pan | inserts4 | sends3"
        );
        assert_eq!(
            at(340.0, 112.0),
            "name/switches/level+pan | inserts2/sends2"
        );
        assert_eq!(at(340.0, 66.0), "name/switches | level+pan/inserts1 -sends");
        // One row high: what you reach for most.
        assert_eq!(at(300.0, 38.0), "name | switches -pan,sends,inserts,level");
        assert_eq!(at(90.0, 38.0), "name -pan,sends,inserts,level,switches");
    }

    #[test]
    fn it_fills_the_room_there_is() {
        let l = arrange(&mix(), 700.0, 66.0, FOUR);
        assert!((needs(&l.columns) - 700.0).abs() < 4.0, "{l:?}");
        let low = arrange(&mix(), 480.0, 104.0, FOUR).columns[1].row;
        let high = arrange(&mix(), 480.0, 150.0, FOUR).columns[1].row;
        assert!(high > low, "{high} {low}");
    }

    #[test]
    fn parts_go_in_your_order_and_the_name_is_always_there() {
        let own = whole(&[Part::Sends, Part::Pan, Part::Sends]);
        assert_eq!(own, [Part::Name, Part::Sends, Part::Pan]);
        let own = whole(&[Part::Inserts, Part::Name]);
        assert_eq!(said(&arrange(&own, 400.0, 60.0, FOUR)), "inserts2 | name");
        assert_eq!(whole(&[]), [Part::Name]);
        for p in Part::ALL {
            assert_eq!(Part::parse(p.as_str()), Some(p));
        }
        assert_eq!(Part::parse("kazoo"), None);
    }

    #[test]
    fn a_part_lands_where_it_is_let_go() {
        use egui::{pos2, Rect};
        let r = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), egui::vec2(100.0, 20.0));
        // Two under each other, and one in the next column.
        let all = [r(0.0, 0.0), r(0.0, 30.0), r(120.0, 0.0)];
        for (at, before) in [
            (pos2(50.0, 2.0), 0),
            (pos2(50.0, 18.0), 1),
            (pos2(50.0, 45.0), 2),
            (pos2(115.0, 5.0), 2),
            (pos2(400.0, 5.0), 3),
            (pos2(50.0, -90.0), 0),
        ] {
            assert_eq!(spot(&all, at), before, "{at:?}");
        }
        assert_eq!(spot(&[], pos2(5.0, 5.0)), 0);
        let own = [Part::Name, Part::Level, Part::Pan];
        assert_eq!(
            moved(&own, Part::Pan, Some(0)),
            [Part::Pan, Part::Name, Part::Level]
        );
        assert_eq!(moved(&own, Part::Sends, Some(9)).last(), Some(&Part::Sends));
        assert_eq!(moved(&own, Part::Level, None), [Part::Name, Part::Pan]);
        assert_eq!(moved(&own, Part::Name, None), own, "a track has a name");
    }

    fn any_parts() -> impl Strategy<Value = Vec<Part>> {
        proptest::collection::vec(proptest::sample::select(Part::ALL.to_vec()), 0..9)
            .prop_map(|p| whole(&p))
    }

    proptest! {
        #[test]
        fn nothing_runs_over_or_gets_lost_at_any_size(
            parts in any_parts(), w in 0.0f32..1_200.0, h in 0.0f32..600.0,
            inserts in 0usize..40, sends in 0usize..40,
        ) {
            let l = arrange(&parts, w, h, Counts { inserts, sends });
            prop_assert!(needs(&l.columns) <= w.max(LEFT + RIGHT) + 0.1, "{:?}", l);
            for c in &l.columns {
                let tall: f32 = c.lines.iter().map(|x| x.height).sum();
                let tall = tall + GAP * (c.lines.len() - 1) as f32;
                prop_assert!(tall <= (h - 2.0 * TOP).max(h).max(1.0) + 0.1);
                prop_assert!(c.lines.len() == 1 || tall <= h - 2.0 * TOP + 0.1);
            }
            let cells = l.columns.iter().flat_map(|c| &c.lines).flat_map(|l| &l.cells);
            let mut there: Vec<Part> = cells.map(|c| c.part).chain(l.folded).collect();
            let mut asked = parts;
            there.sort();
            asked.sort();
            prop_assert_eq!(there, asked);
        }

        #[test]
        fn wider_is_never_taller(parts in any_parts(), inserts in 0usize..12, sends in 0usize..6) {
            let counts = Counts { inserts, sends };
            let mut before = f32::INFINITY;
            for w in (100..900).step_by(7) {
                let h = flow(&parts, w as f32, counts);
                prop_assert!(h <= before, "{} at {} after {}", h, w, before);
                before = h;
                // By itself nothing is folded, unless it's as tall as it gets.
                let l = arrange(&parts, w as f32, h, counts);
                prop_assert!(l.folded.is_empty() || h == TALLEST, "{:?}", l);
            }
        }
    }
}
