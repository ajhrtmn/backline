//! Whose sound it was: when the guard at the device shuts because the whole
//! of it is far too loud, which row made it so (alpha piece 2).
//!
//! A scream is as loud in every stack and bus it goes through. So: begin with
//! the loudest row, and go upstream for as long as something that plays into
//! it is about as loud.

use crate::song::EngineSong;
use crate::steps::sends_of;

/// A row under this can't be what made the whole of it scream, in dB over
/// full scale: the guard shuts at +18.
const LOUD_DB: f64 = 6.0;
/// "About as loud", in dB.
const NEAR_DB: f64 = 6.0;

impl EngineSong {
    /// The row that's to blame, by how loud each was just now (dB, by row).
    /// None: no one of them, but all together, or a plugin on the master.
    pub fn loudest_source(&self, peaks: &[f64]) -> Option<usize> {
        let peak = |i: usize| match peaks.get(i) {
            Some(p) if !p.is_nan() => *p,
            _ => f64::NEG_INFINITY,
        };
        let ways = self.ways();
        let into = |from: usize, to: usize| {
            ways[from].to == Some(to)
                || (ways[from].sends
                    && sends_of(&self.nodes[from])
                        .iter()
                        .any(|s| usize::try_from(s.to).ok() == Some(to)))
        };
        let loudest = |rows: &mut dyn Iterator<Item = usize>| {
            rows.max_by(|a, b| peak(*a).total_cmp(&peak(*b)).then(b.cmp(a)))
        };
        let mut all = (0..self.nodes.len()).filter(|&i| ways[i].heard || ways[i].sends);
        let mut at = loudest(&mut all).filter(|&i| peak(i) >= LOUD_DB)?;
        // Round in a circle at most once.
        let mut been = vec![false; self.nodes.len()];
        loop {
            been[at] = true;
            let mut feeds = (0..self.nodes.len())
                .filter(|&i| !been[i] && into(i, at) && peak(i) >= peak(at) - NEAR_DB);
            match loudest(&mut feeds) {
                Some(i) => at = i,
                None => return Some(at),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{song_from, EngineSong};
    use bl_commands::{CommandLog, Context};
    use bl_model::Project;

    /// Band (a stack) [Kick, Synth], Vox that sends to Verb, Bus with Keys.
    fn song(lines: &[&str]) -> EngineSong {
        let mut p = Project::new(Some(1)).unwrap();
        let mut log = CommandLog::default();
        let band = [
            "track.add stack Band",
            "track.add audio Kick --in Band",
            "track.add audio Synth --in Band",
            "track.add audio Vox",
            "track.add audio Keys",
            "track.add aux Bus",
            "track.add aux Verb",
            "send.set Vox Verb -3",
            "track.output Keys Bus",
        ];
        for line in band.iter().chain(lines) {
            let done = log.run(&mut p, line, &Context { now_ms: 0 });
            done.unwrap_or_else(|e| panic!("{line}: {e}"));
        }
        let none = Default::default();
        song_from(&p.snapshot(), &[], (0, 0), &none, &EngineSong::blank())
    }

    /// Who's to blame when these are this loud, and the rest at -12 dB.
    fn who(s: &EngineSong, loud: &[(&str, f64)]) -> String {
        let peak = |name: &str| {
            let found = loud.iter().find(|l| l.0 == name);
            found.map_or(-12.0, |l| l.1)
        };
        let peaks: Vec<f64> = s.rows().iter().map(|n| peak(&n.name)).collect();
        let row = s.loudest_source(&peaks);
        row.map_or("nobody".into(), |i| s.rows()[i].name.clone())
    }

    #[test]
    fn the_track_is_to_blame_and_not_what_it_plays_through() {
        let s = song(&[]);
        assert_eq!(who(&s, &[("Vox", 40.0)]), "Vox");
        // Its stack, its bus, or what it sends to is as loud, or a bit louder.
        assert_eq!(who(&s, &[("Synth", 40.0), ("Band", 41.5)]), "Synth");
        assert_eq!(who(&s, &[("Keys", 30.0), ("Bus", 30.0)]), "Keys");
        assert_eq!(who(&s, &[("Vox", 40.0), ("Verb", 44.0)]), "Vox");
        // Of two, the louder.
        assert_eq!(who(&s, &[("Synth", 40.0), ("Vox", 39.0)]), "Synth");
    }

    #[test]
    fn a_plugin_on_a_stack_or_a_bus_is_that_ones_own_fault() {
        let s = song(&[]);
        assert_eq!(who(&s, &[("Band", 40.0)]), "Band");
        assert_eq!(who(&s, &[("Vox", 2.0), ("Verb", 60.0)]), "Verb");
    }

    #[test]
    fn a_muted_track_or_nobody_in_particular_is_not_to_blame() {
        let s = song(&["mute Synth on"]);
        assert_eq!(who(&s, &[("Synth", 40.0), ("Vox", 20.0)]), "Vox");
        assert_eq!(who(&s, &[("Synth", 40.0)]), "nobody");
        // Everything at once, or a plugin on the master.
        assert_eq!(who(&s, &[("Vox", 5.0), ("Kick", 5.0)]), "nobody");
        assert_eq!(EngineSong::blank().loudest_source(&[]), None);
    }

    #[test]
    fn any_numbers_at_all_have_an_answer() {
        let s = song(&["send.set Verb Bus 0", "send.set Bus Band 0"]);
        let odd = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -0.0];
        for a in odd {
            for b in odd {
                for short in 0..=s.rows().len() {
                    let peaks: Vec<f64> = (0..short).map(|i| [a, b, 40.0][i % 3]).collect();
                    assert!(s.loudest_source(&peaks).is_none_or(|i| i < s.rows().len()));
                }
            }
        }
    }
}
