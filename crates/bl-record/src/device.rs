//! Which audio device to use, over time. Somebody chose one; it's unplugged,
//! plugged in again, taken by another program or set to another rate, and
//! the system hands us another in the meantime. Pure: what's there now goes
//! in, and what to open and what to say comes out. Nothing is changed under a
//! song that plays or records.

/// A device that's back needs a moment before it can be opened.
const SETTLE_MS: i64 = 1_000;
/// So often it's tried, each time after twice as long.
const TRIES: u32 = 5;
/// Two programs that each set the rate back would go on for ever: one that
/// does it again this soon has it its way.
const AGAIN_MS: i64 = 60_000;

/// Names as the driver gives them; "" for none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Setup {
    pub driver: String,
    pub input: String,
    pub output: String,
    pub rate: u32,
}

impl Setup {
    /// What to call it.
    fn name(&self) -> &str {
        match self.output.is_empty() {
            true => &self.input,
            false => &self.output,
        }
    }

    fn is_none(&self) -> bool {
        self.input.is_empty() && self.output.is_empty()
    }

    fn same_device(&self, o: &Setup) -> bool {
        (&self.driver, &self.input, &self.output) == (&o.driver, &o.input, &o.output)
    }
}

/// What there is at a look.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    /// None is open: all empty.
    pub open: Setup,
    /// The chosen driver's devices.
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    /// The song plays or records.
    pub busy: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Act {
    pub open: Option<Setup>,
    pub says: String,
}

#[derive(Debug, Default)]
pub struct Keeper {
    chosen: Setup,
    away: bool,
    /// It's there again since then, and was tried so often.
    back: Option<i64>,
    tries: u32,
    given_up: bool,
    /// The rate is another, and the song was playing: for when it stops.
    later: bool,
    /// When the rate was last set back.
    set_back: Option<i64>,
}

fn khz(rate: u32) -> String {
    let k = format!("{:.1}", f64::from(rate) / 1_000.0);
    format!("{} kHz", k.trim_end_matches(".0"))
}

impl Keeper {
    /// Somebody chose this, or it's what was open when Backline started.
    pub fn choose(&mut self, s: Setup) {
        *self = Keeper {
            chosen: s,
            ..Keeper::default()
        };
    }

    /// Whether to look again soon, though nothing says it changed.
    pub fn waits(&self) -> bool {
        self.away && !self.given_up || self.later || self.set_back.is_some()
    }

    pub fn look(&mut self, now_ms: i64, seen: &Seen) -> Act {
        if self.chosen.is_none() {
            // Whatever comes first is what's used.
            self.chosen = seen.open.clone();
            return Act::default();
        }
        if self.chosen.same_device(&seen.open) {
            return self.is_open(now_ms, seen);
        }
        let has = |all: &[String], name: &str| name.is_empty() || all.iter().any(|n| n == name);
        let there =
            has(&seen.inputs, &self.chosen.input) && has(&seen.outputs, &self.chosen.output);
        let mut act = Act::default();
        if !self.away {
            self.away = true;
            act.says = self.gone(&seen.open, there);
        }
        if !there {
            (self.back, self.tries, self.given_up) = (None, 0, false);
            return act;
        }
        let back = *self.back.get_or_insert(now_ms);
        let due = back.saturating_add(SETTLE_MS << self.tries.min(TRIES));
        if seen.busy || self.given_up || now_ms < due {
            return act;
        }
        if self.tries >= TRIES {
            self.given_up = true;
            act.says = format!(
                "{} is there but doesn't open: another program may have it. Pick it in Settings to try again",
                self.chosen.name()
            );
            return act;
        }
        self.tries += 1;
        self.back = Some(now_ms);
        act.open = Some(self.chosen.clone());
        act
    }

    fn gone(&self, open: &Setup, there: bool) -> String {
        let name = self.chosen.name();
        let what = match there {
            true => "was taken over or closed",
            false => "was unplugged",
        };
        match open.is_none() {
            true => format!("{name} {what}. It's used again as soon as it's back"),
            false => format!("{name} {what}. Until it's back you're on {}", open.name()),
        }
    }

    /// The chosen one is open: at the rate it should be?
    fn is_open(&mut self, now_ms: i64, seen: &Seen) -> Act {
        let mut act = Act::default();
        let name = self.chosen.name().to_owned();
        if std::mem::take(&mut self.away) {
            act.says = format!("{name} is back and in use");
            (self.back, self.tries, self.given_up) = (None, 0, false);
        }
        let again = self
            .set_back
            .filter(|t| now_ms.saturating_sub(*t) < AGAIN_MS);
        self.set_back = again;
        let (was, is) = (self.chosen.rate, seen.open.rate);
        let other = was != is && was != 0 && is != 0;
        self.later = other && seen.busy;
        if !other || seen.busy {
            return act;
        }
        if again.is_some() {
            self.chosen.rate = is;
            self.set_back = None;
            act.says = format!(
                "Another program keeps {name} at {}, so Backline uses that. The song keeps its own rate",
                khz(is)
            );
            return act;
        }
        self.set_back = Some(now_ms);
        act.open = Some(self.chosen.clone());
        act.says = format!(
            "Another program set {name} to {}: it's back at {}",
            khz(is),
            khz(was)
        );
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk() -> Setup {
        Setup {
            driver: "D".into(),
            input: "Desk".into(),
            output: "Desk".into(),
            rate: 48_000,
        }
    }

    fn laptop() -> Setup {
        Setup {
            input: "Mic".into(),
            output: "Speakers".into(),
            rate: 44_100,
            ..desk()
        }
    }

    fn seen(open: Setup, desk_there: bool) -> Seen {
        let all = |own: &str| {
            let desk = desk_there.then(|| "Desk".to_string());
            desk.into_iter().chain([own.to_string()]).collect()
        };
        Seen {
            open,
            inputs: all("Mic"),
            outputs: all("Speakers"),
            busy: false,
        }
    }

    fn keeper() -> Keeper {
        let mut k = Keeper::default();
        k.choose(desk());
        k
    }

    #[test]
    fn unplugged_and_plugged_in_again_it_goes_on_as_it_was() {
        let mut k = keeper();
        assert_eq!(k.look(0, &seen(desk(), true)), Act::default());
        let a = k.look(1_000, &seen(laptop(), false));
        assert_eq!(
            a.says,
            "Desk was unplugged. Until it's back you're on Speakers"
        );
        assert!(a.open.is_none() && k.waits());
        // Said once.
        assert_eq!(k.look(2_000, &seen(laptop(), false)), Act::default());
        // Back: after a moment it's opened, with the rate it had.
        assert_eq!(k.look(9_000, &seen(laptop(), true)), Act::default());
        assert_eq!(k.look(10_000, &seen(laptop(), true)).open, Some(desk()));
        let a = k.look(10_100, &seen(desk(), true));
        assert_eq!((a.open, &*a.says), (None, "Desk is back and in use"));
        assert!(!k.waits());
    }

    #[test]
    fn nothing_is_changed_under_a_song_that_plays_or_records() {
        let mut k = keeper();
        k.look(0, &seen(laptop(), false));
        let busy = Seen {
            busy: true,
            ..seen(laptop(), true)
        };
        for t in 1..100 {
            assert_eq!(k.look(t * 1_000, &busy).open, None);
        }
        assert_eq!(k.look(100_000, &seen(laptop(), true)).open, Some(desk()));
        // The same goes for the rate.
        let mut k = keeper();
        let mut other = seen(desk(), true);
        (other.open.rate, other.busy) = (44_100, true);
        assert_eq!(k.look(0, &other), Act::default());
        other.busy = false;
        assert_eq!(k.look(1, &other).open, Some(desk()));
    }

    #[test]
    fn one_that_another_program_holds_is_tried_a_few_times_and_then_left() {
        let mut k = keeper();
        let a = k.look(0, &seen(Setup::default(), true));
        assert_eq!(
            a.says,
            "Desk was taken over or closed. It's used again as soon as it's back"
        );
        let all: Vec<Act> = (1..600)
            .map(|t| k.look(t * 1_000, &seen(Setup::default(), true)))
            .filter(|a| *a != Act::default())
            .collect();
        assert_eq!(all.iter().filter(|a| a.open.is_some()).count(), 5);
        assert!(all.last().unwrap().says.contains("doesn't open"));
        assert!(!k.waits());
        // Unplugged and plugged in again, there's hope again.
        k.look(700_000, &seen(Setup::default(), false));
        k.look(701_000, &seen(Setup::default(), true));
        assert!(k
            .look(702_000, &seen(Setup::default(), true))
            .open
            .is_some());
    }

    #[test]
    fn a_rate_another_program_set_is_set_back_once_and_no_tug_of_war() {
        let mut k = keeper();
        let mut other = seen(desk(), true);
        other.open.rate = 44_100;
        let a = k.look(0, &other);
        assert_eq!(a.open, Some(desk()));
        assert_eq!(
            a.says,
            "Another program set Desk to 44.1 kHz: it's back at 48 kHz"
        );
        assert_eq!(k.look(100, &seen(desk(), true)), Act::default());
        let a = k.look(5_000, &other);
        assert!(a.open.is_none() && a.says.contains("keeps Desk at 44.1 kHz"));
        assert_eq!(k.look(6_000, &other), Act::default());
    }

    #[test]
    fn picking_another_one_is_a_choice_and_not_a_loss() {
        let mut k = keeper();
        k.look(0, &seen(laptop(), false));
        k.choose(laptop());
        assert_eq!(k.look(9_000, &seen(laptop(), true)), Act::default());
        assert_eq!(k.look(99_000, &seen(laptop(), true)), Act::default());
    }

    #[test]
    fn any_run_of_plugs_and_programs_ends_on_the_chosen_device_once_its_there() {
        // A small generator of its own: the same runs every time.
        let mut x = 7u64;
        let mut any = |n: u64| {
            x = x
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (x >> 33) % n
        };
        for run in 0..500 {
            let (mut k, mut open, mut there, mut t) = (keeper(), desk(), true, 0);
            let step = |k: &mut Keeper, open: &mut Setup, there: bool, busy: bool, t: i64| {
                let s = Seen {
                    busy,
                    ..seen(open.clone(), there)
                };
                if let Some(s) = k.look(t, &s).open {
                    assert!(there && !busy, "run {run}");
                    *open = s;
                }
            };
            for _ in 0..40 {
                t += any(4_000) as i64;
                match any(4) {
                    0 => {
                        there = false;
                        open = laptop();
                    }
                    1 => there = true,
                    2 if there && open == desk() => open.rate = 44_100,
                    _ => {}
                }
                step(&mut k, &mut open, there, any(3) == 0, t);
            }
            // A last unplugging clears what was given up.
            for (there, n) in [(false, 1), (true, 60)] {
                if !there {
                    open = laptop();
                }
                for _ in 0..n {
                    t += 1_000;
                    step(&mut k, &mut open, there, false, t);
                }
            }
            assert!(open.same_device(&desk()), "run {run}: {open:?}");
        }
    }

    #[test]
    fn a_rate_changed_under_a_playing_song_is_set_back_when_it_stops() {
        let desk = Setup {
            driver: "Core".into(),
            input: "Desk".into(),
            output: "Desk".into(),
            rate: 48_000,
        };
        let mut k = Keeper::default();
        k.choose(desk.clone());
        let mut seen = Seen {
            open: Setup {
                rate: 44_100,
                ..desk
            },
            busy: true,
            ..Seen::default()
        };
        assert_eq!(k.look(0, &seen), Act::default());
        assert!(k.waits(), "or nobody would look when it stops");
        seen.busy = false;
        let act = k.look(5_000, &seen);
        assert_eq!(act.open.map(|s| s.rate), Some(48_000));
    }
}
