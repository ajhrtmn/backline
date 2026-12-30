//! What to say while somebody records, before it's too late to do something
//! about it. Pure: what the device, the disk and the recorder report goes in,
//! and what's true now comes out, the most urgent first. It never stops
//! anything; that's for the person, or for a disk that's really full.

use crate::tape::Live;

/// Silence at the start of a take is normal, but this much of nothing at all
/// from an input isn't.
const NOTHING_SECONDS: f64 = 2.0;
/// An open microphone in a silent room is louder than this (-80 dBFS).
const NOTHING: f32 = 0.000_1;
/// Kept free, so that the song itself can still be saved.
const KEPT_BYTES: u64 = 100 << 20;
/// From here on it's said how much still fits.
const SOON_FULL_SECONDS: u64 = 10 * 60;
/// As many tracks as one sentence names.
const NAMES: usize = 3;

/// What's around the recording.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Around<'a> {
    /// Free where the recording goes; none if nobody knows.
    pub free: Option<u64>,
    /// The system doesn't let Backline hear the microphone.
    pub refused: bool,
    /// The input device's name, if there is one.
    pub device: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Refused,
    NothingIn,
    Room,
    Gap,
    Clipped,
}

/// One thing to say, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub what: What,
    pub says: String,
    pub tells: String,
}

/// How many seconds of recording fit, at so many bytes a second.
pub fn room(free: u64, bytes_per_second: u64) -> Option<u64> {
    free.saturating_sub(KEPT_BYTES)
        .checked_div(bytes_per_second)
}

/// "3 h 20 min", rounded down: it must not promise what isn't there.
pub fn long(seconds: u64) -> String {
    let (h, m) = (seconds / 3_600, seconds / 60 % 60);
    match (h, m) {
        (0, 0) => "less than a minute".into(),
        (0, m) => format!("{m} min"),
        (h, _) if h >= 100 => "more than 100 h".into(),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// For the Record button, before anybody presses it.
pub fn fits(free: Option<u64>, rate: u32, channels: u64) -> String {
    let bytes = crate::tape::bytes_a_second(rate, channels.max(1));
    match free.and_then(|f| room(f, bytes)) {
        Some(s) => format!("Room for {} of recording", long(s)),
        None => String::new(),
    }
}

fn names(all: &[&str]) -> String {
    let named = |n: &&str| format!("\"{n}\"");
    match all {
        [] => String::new(),
        [one] => named(one),
        [some @ .., last] if all.len() <= NAMES => {
            let some: Vec<String> = some.iter().map(named).collect();
            format!("{} and {}", some.join(", "), named(last))
        }
        _ => format!("{} tracks", all.len()),
    }
}

/// What's true of a recording now.
pub fn words(live: &Live, around: &Around) -> Vec<Word> {
    let mut out = Vec::new();
    let mut say = |what, says: String, tells: String| out.push(Word { what, says, tells });
    let named = |which: &dyn Fn(&crate::tape::LiveTrack) -> bool| -> Vec<&str> {
        let some = live.tracks.iter().filter(|t| which(t));
        some.map(|t| t.name.as_str()).collect()
    };

    let long_enough = live.heard as f64 >= NOTHING_SECONDS * f64::from(live.rate.max(1));
    let silent = match long_enough {
        true => named(&|t| t.loudest < NOTHING),
        false => Vec::new(),
    };
    if !silent.is_empty() && around.refused {
        say(
            What::Refused,
            "Nothing is coming in: this computer doesn't let Backline hear the microphone".into(),
            "Allow it in the system's settings".into(),
        );
    } else if !silent.is_empty() {
        let on = match silent.len() == live.tracks.len() && silent.len() > 1 {
            true => "any track".into(),
            false => names(&silent),
        };
        let from = match around.device {
            "" => String::new(),
            d => format!(" of {d}"),
        };
        say(
            What::NothingIn,
            format!("Nothing is coming in on {on}"),
            format!("Look at the cable, the gain and the mute button, and which input{from} it is"),
        );
    }
    if let Some(s) = around.free.and_then(|f| room(f, live.bytes_per_second)) {
        if s < SOON_FULL_SECONDS {
            say(
                What::Room,
                format!("The disk has room for {} more", long(s)),
                "Clean Up, or empty the bin, when this take is done".into(),
            );
        }
    }
    if live.lost > 0 {
        let s = live.lost as f64 / f64::from(live.rate.max(1));
        say(
            What::Gap,
            format!(
                "The disk is too slow: {:.1} seconds are missing",
                s.max(0.1)
            ),
            "It's marked on the take".into(),
        );
    } else if live.dropouts > 0 {
        let times = match live.dropouts {
            1 => "once".into(),
            n => format!("{n} times"),
        };
        say(
            What::Gap,
            format!("The sound dropped out {times}"),
            "It's marked on the take. A bigger buffer in Settings helps".into(),
        );
    }
    let clipped = named(&|t| t.clipped > 0);
    if !clipped.is_empty() {
        say(
            What::Clipped,
            format!("Too loud on {}", names(&clipped)),
            "Turn the gain down on the interface. It's marked on the take".into(),
        );
    }
    out
}

/// Whether the computer was asleep between two looks: time went by, and next
/// to none of it was heard. A window that was only busy missed no sound.
pub fn slept(wall_ms: f64, heard_ms: f64) -> bool {
    wall_ms >= 5_000.0 && heard_ms < wall_ms / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tape::LiveTrack;

    fn live(seconds: f64, tracks: &[(&str, f32, u32)]) -> Live {
        Live {
            rate: 48_000,
            heard: (seconds * 48_000.0) as i64,
            bytes_per_second: 144_000,
            tracks: (tracks.iter())
                .map(|(name, loudest, clipped)| LiveTrack {
                    name: (*name).into(),
                    loudest: *loudest,
                    clipped: *clipped,
                })
                .collect(),
            ..Live::default()
        }
    }

    fn whats(l: &Live, a: &Around) -> Vec<What> {
        words(l, a).iter().map(|w| w.what).collect()
    }

    #[test]
    fn nothing_coming_in_is_said_after_two_seconds_and_not_before() {
        let dead = [("Vox", 0.0, 0)];
        assert_eq!(whats(&live(1.9, &dead), &Around::default()), []);
        let w = words(&live(2.0, &dead), &Around::default());
        assert_eq!(w[0].says, "Nothing is coming in on \"Vox\"");
        // A quiet room before the first note is something.
        let room = [("Vox", 0.000_3, 0)];
        assert_eq!(whats(&live(60.0, &room), &Around::default()), []);
    }

    #[test]
    fn only_the_silent_ones_are_named_and_the_likeliest_reason_is_given() {
        let l = live(5.0, &[("Vox", 0.2, 0), ("Gtr", 0.0, 0), ("Bass", 0.0, 0)]);
        let a = Around {
            device: "Desk",
            ..Around::default()
        };
        let w = words(&l, &a);
        assert_eq!(w[0].says, "Nothing is coming in on \"Gtr\" and \"Bass\"");
        assert!(w[0].tells.contains("of Desk"), "{}", w[0].tells);
        let refused = Around { refused: true, ..a };
        assert_eq!(whats(&l, &refused), [What::Refused]);
        // Refused by the settings but heard all the same: nothing to say.
        assert_eq!(whats(&live(5.0, &[("Vox", 0.2, 0)]), &refused), []);
    }

    #[test]
    fn how_much_fits_is_said_below_ten_minutes_and_never_promises_too_much() {
        let l = live(5.0, &[("Vox", 0.2, 0)]);
        let free = |seconds: u64| Around {
            free: Some(KEPT_BYTES + seconds * 144_000 + 143_999),
            ..Around::default()
        };
        assert_eq!(whats(&l, &free(600)), []);
        let w = words(&l, &free(599));
        assert_eq!(w[0].says, "The disk has room for 9 min more");
        let w = words(&l, &free(59));
        assert_eq!(w[0].says, "The disk has room for less than a minute more");
        for free in [0, 1, KEPT_BYTES] {
            let a = Around {
                free: Some(free),
                ..Around::default()
            };
            assert_eq!(whats(&l, &a), [What::Room], "{free}");
        }
    }

    #[test]
    fn the_record_button_says_what_fits() {
        assert_eq!(fits(None, 48_000, 1), "");
        let hours = |h: u64| Some(KEPT_BYTES + h * 3_600 * 144_000);
        assert_eq!(fits(hours(3), 48_000, 1), "Room for 3 h of recording");
        assert_eq!(
            fits(hours(3), 48_000, 2),
            "Room for 1 h 30 min of recording"
        );
        assert_eq!(
            fits(Some(u64::MAX), 48_000, 1),
            "Room for more than 100 h of recording"
        );
        assert_eq!(fits(Some(0), 0, 0), "", "no rate, no promise");
    }

    #[test]
    fn a_take_that_is_too_loud_or_has_a_hole_says_so() {
        let mut l = live(5.0, &[("Vox", 1.0, 3)]);
        l.dropouts = 2;
        let w = words(&l, &Around::default());
        assert_eq!(w[0].says, "The sound dropped out 2 times");
        assert_eq!(w[1].says, "Too loud on \"Vox\"");
        l.lost = 24_000;
        let w = words(&l, &Around::default());
        assert_eq!(w[0].says, "The disk is too slow: 0.5 seconds are missing");
    }

    #[test]
    fn sixty_four_tracks_make_one_short_sentence() {
        let all: Vec<String> = (0..64).map(|k| format!("Track {k}")).collect();
        let all: Vec<(&str, f32, u32)> = all.iter().map(|n| (&**n, 0.0, 1)).collect();
        let w = words(&live(9.0, &all), &Around::default());
        assert_eq!(w[0].says, "Nothing is coming in on any track");
        assert_eq!(w[1].says, "Too loud on 64 tracks");
    }

    #[test]
    fn a_closed_lid_is_sleep_and_a_busy_window_isnt() {
        assert!(slept(3_600_000.0, 20.0));
        assert!(
            !slept(8_000.0, 7_990.0),
            "the window hung, the sound went on"
        );
        assert!(!slept(900.0, 0.0));
        assert!(!slept(f64::NAN, 0.0) && !slept(-5.0, 0.0));
    }
}
