//! One of our plugins in its slot, as every engine runs it: the plugin, how
//! much of it is heard, a bypass that's as late as it is, gain-match and
//! delta listen, and the lanes, hands and modulators that move its settings.
//!
//! Whoever runs it says for each block how it's [`Set`]. Everything is made
//! in [`Slot::new`]; [`Slot::process`] allocates, locks and waits for nothing.

use crate::automation::{LaneReader, LaneSet};
use crate::{
    make, peak_of, spec, wetness, Beats, DryLine, Fade, GainMatch, ModRack, ParamSpec, Processor,
    BLEND, MAX_BLOCK,
};

/// How a slot is set, for a block.
pub struct Set<'a> {
    /// Where a setting's knob stands, by its number; the blend comes after
    /// the plugin's own.
    pub knob: &'a dyn Fn(usize) -> f32,
    /// A knob isn't where it was.
    pub moved: bool,
    pub lanes: &'a LaneSet,
    /// Those aren't the lanes of the last block.
    pub other_lanes: bool,
    /// Pass the dry sound, as late as the plugin makes it. One that adds no
    /// delay is left out by whoever runs it.
    pub bypass: bool,
    pub gain_match: bool,
    pub delta: bool,
    /// Forget what was heard first (a jump).
    pub fresh: bool,
    /// Where the song is as the block starts, in frames.
    pub at: i64,
    /// Whether it moves on with the block. Stopped, what moves by itself
    /// runs on freely, and lanes hold what they say there.
    pub rolls: bool,
    /// The beats at a time in the song, in seconds.
    pub beats: &'a dyn Fn(f64) -> Beats,
}

/// See the module. One for each insert.
pub struct Slot {
    plugin: Box<dyn Processor>,
    params: &'static [ParamSpec],
    dry: Dry,
    matcher: Option<Box<GainMatch>>,
    rack: ModRack,
    reader: LaneReader,
    bypassed: bool,
}

/// The dry sound, as late as the plugin makes the wet one, and how much of
/// it is heard: for the blend, and for a bypass.
struct Dry {
    line: DryLine,
    blend: Fade,
    bypass: Fade,
    /// How much is to be wet, in percent.
    to: f32,
}

/// Longest block taken at once while some of the dry sound is heard.
const DRY_BLOCK: usize = 256;

impl Slot {
    /// A plugin of ours by its kind, at `rate`. None for one we don't run.
    pub fn new(kind: &str, rate: f64) -> Option<Slot> {
        let plugin = make(kind, rate)?;
        Some(Slot {
            dry: Dry {
                line: DryLine::new(plugin.latency(), DRY_BLOCK, rate),
                blend: Fade::new(rate),
                bypass: Fade::new(rate),
                to: BLEND.default,
            },
            plugin,
            params: spec(kind)?.params,
            matcher: None,
            rack: ModRack::new(rate),
            reader: LaneReader::new(rate),
            bypassed: false,
        })
    }

    /// Make room for gain-match and delta listen: without, they do nothing.
    pub fn can_match(&mut self, rate: f64) {
        if self.matcher.is_none() {
            self.matcher = Some(Box::new(GainMatch::new(rate)));
        }
    }

    /// The same with one made beforehand, if it has none: that takes no
    /// memory.
    pub fn match_with(&mut self, matcher: &mut Option<Box<GainMatch>>) {
        if self.matcher.is_none() {
            std::mem::swap(&mut self.matcher, matcher);
        }
    }

    /// Add a modulator, with the settings it moves and how far. False for a
    /// kind we don't know.
    pub fn add_modulator(&mut self, kind: &str, values: &[f32], targets: &[(usize, f32)]) -> bool {
        self.rack.add_to_insert(self.params, kind, values, targets)
    }

    pub fn params(&self) -> &'static [ParamSpec] {
        self.params
    }

    /// Frames of delay it adds.
    pub fn latency(&self) -> usize {
        self.plugin.latency()
    }

    /// Whether it listens to a key.
    pub fn keyed(&self) -> bool {
        self.plugin.keyed()
    }

    /// Gain reduction now, in dB (0 or below).
    pub fn reduction_db(&self) -> f32 {
        if self.bypassed {
            0.0
        } else {
            self.plugin.reduction_db()
        }
    }

    /// The gain-match trim now, in dB.
    pub fn trim_db(&self) -> f32 {
        self.matcher.as_ref().map_or(0.0, |m| m.trim_db())
    }

    /// The settings that are moved, and where each stands on its travel.
    pub fn positions(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.rack.positions()
    }

    /// Process a block in place, one channel or two, listening to `key` (as
    /// long as the block) if there is one. Gives where the song is after it.
    /// Audio thread.
    pub fn process(&mut self, set: &Set, channels: &mut [&mut [f32]], key: &[&[f32]]) -> i64 {
        let n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        let Slot {
            plugin,
            params,
            dry,
            matcher,
            rack,
            reader,
            bypassed,
        } = self;
        let (blend, knob, lanes) = (params.len(), set.knob, set.lanes);
        let put = |p: &mut Box<dyn Processor>, dry: &mut Dry, i: usize, v: f32| {
            if i == blend {
                dry.to = v;
            } else {
                p.set(i, v);
            }
        };
        // Other lanes: every setting is said again, those a lane let go of too.
        if set.other_lanes {
            reader.forget();
        }
        if set.moved || set.other_lanes {
            for i in 0..=blend {
                if reader.value(lanes, i).is_none() {
                    put(plugin, dry, i, knob(i));
                }
            }
        }
        let mut at = set.at;
        if set.rolls {
            rack.place(at);
        }
        reader.hold(lanes, at, |i| put(plugin, dry, i, knob(i)));
        let held = reader.follows(lanes);
        let late = dry.line.late() > 0;
        let out = if set.bypass && late { 0.0 } else { 1.0 };
        if set.fresh {
            plugin.reset();
            if let Some(m) = matcher {
                m.reset();
            }
            rack.reset();
            dry.line.reset();
        }
        *bypassed = set.bypass;
        let (matching, delta) = (set.gain_match, set.delta);
        // Measure only when someone listens to the result, or the trim still
        // has to ease back to unity.
        let mut measure = matcher
            .as_mut()
            .filter(|m| matching || delta || m.trim_db() != 0.0);
        let mut done = 0;
        while done < n {
            let mut len = if rack.is_empty() {
                (n - done).min(MAX_BLOCK)
            } else {
                rack.step_len(n - done)
            };
            if held {
                reader.step(lanes, at, |i, v| {
                    if !rack.moves(i) {
                        put(plugin, dry, i, v);
                    }
                });
                if set.rolls {
                    len = reader.run(lanes, at, len);
                }
            }
            if !(dry.bypass.rests_at(out) && dry.blend.rests_at(wetness(dry.to))) {
                len = len.min(DRY_BLOCK);
            }
            let part = done..done + len;
            let heard = |k: usize| key.get(k).and_then(|k| k.get(part.clone())).unwrap_or(&[]);
            let both = [heard(0), heard(1)];
            let key: &[&[f32]] = match (both[0].is_empty(), both[1].is_empty()) {
                (true, _) => &[],
                (false, true) => &both[..1],
                (false, false) => &both,
            };
            let mut run = |ch: &mut [&mut [f32]]| {
                // The modulators hear this step's sound, then move the
                // settings it plays with.
                if !rack.is_empty() {
                    rack.hear(peak_of(ch), len);
                    let base = |i: usize| {
                        let lane = reader.value(lanes, i).filter(|_| held);
                        lane.unwrap_or_else(|| knob(i))
                    };
                    rack.step(len, set.beats, base, |i, v| put(plugin, dry, i, v));
                }
                let wet = wetness(dry.to);
                let blends = !dry.blend.rests_at(wet);
                if late || blends {
                    dry.line.hear(ch);
                }
                if let Some(m) = &mut measure {
                    m.before(ch);
                }
                plugin.process_keyed(ch, key);
                // What the slot does is judged with its blend.
                if blends {
                    dry.line.cross(ch, 0, &mut dry.blend, wet);
                }
                if let Some(m) = &mut measure {
                    m.after(ch, matching, delta);
                }
                dry.line.cross(ch, 0, &mut dry.bypass, out);
            };
            match channels {
                [l, r, ..] => run(&mut [&mut l[part.clone()], &mut r[part.clone()]]),
                [l] => run(&mut [&mut l[part.clone()]]),
                [] => {}
            }
            done += len;
            if set.rolls {
                at += len as i64;
            }
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(slot: &mut Slot, x: &mut [f32], block: usize, set: impl Fn(i64) -> Set<'static>) {
        let mut at = 0;
        for b in x.chunks_mut(block) {
            at = slot.process(&set(at), &mut [b], &[]);
        }
    }

    fn at_defaults(lanes: &'static LaneSet, at: i64) -> Set<'static> {
        Set {
            knob: &|i| if i == 7 { 100.0 } else { 0.0 },
            moved: false,
            lanes,
            other_lanes: false,
            bypass: false,
            gain_match: false,
            delta: false,
            fresh: false,
            at,
            rolls: true,
            beats: &|s| Beats::steady(s, 120.0, 4.0),
        }
    }

    fn none() -> &'static LaneSet {
        Box::leak(Box::default())
    }

    #[test]
    fn a_kind_we_do_not_run_has_no_slot() {
        assert!(Slot::new("eq", 48_000.0).is_none() && Slot::new("nope", 48_000.0).is_none());
        let slot = Slot::new("limiter", 48_000.0).unwrap();
        assert!(slot.latency() > 0 && !slot.keyed());
        assert!(Slot::new("gate", 48_000.0).unwrap().keyed());
    }

    #[test]
    fn delta_listen_needs_a_matcher_and_plays_what_the_plugin_changed() {
        let none = none();
        let mut x = vec![0.5f32; 4_096];
        // The compressor at its defaults, a constant well over its threshold.
        let listen = |at| Set {
            delta: true,
            ..at_defaults(none, at)
        };
        let mut slot = Slot::new("compressor", 48_000.0).unwrap();
        play(&mut slot, &mut x, 512, listen);
        let without = x.clone();
        let mut x = vec![0.5f32; 4_096];
        let mut slot = Slot::new("compressor", 48_000.0).unwrap();
        slot.can_match(48_000.0);
        play(&mut slot, &mut x, 512, listen);
        for (a, b) in without.iter().zip(&x) {
            assert!((a - 0.5 - b).abs() < 1e-6, "{a} {b}");
        }
        // One made beforehand goes where there's none.
        let mut made = Some(Box::new(GainMatch::new(48_000.0)));
        slot.match_with(&mut made);
        assert!(made.is_some());
        Slot::new("compressor", 48_000.0)
            .unwrap()
            .match_with(&mut made);
        assert!(made.is_none());
    }

    #[test]
    fn a_key_shorter_than_the_block_and_no_sound_at_all_do_no_harm() {
        let none = none();
        let mut slot = Slot::new("compressor", 48_000.0).unwrap();
        let mut x = vec![0.5f32; 64];
        assert_eq!(slot.process(&at_defaults(none, 5), &mut [], &[]), 5);
        assert_eq!(slot.process(&at_defaults(none, 5), &mut [&mut []], &[]), 5);
        let short = [1.0f32; 10];
        let at = slot.process(&at_defaults(none, 5), &mut [&mut x], &[&short, &short]);
        assert!(at == 69 && x.iter().all(|v| v.is_finite()));
    }
}
