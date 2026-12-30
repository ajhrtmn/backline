//! What's said while somebody records, and which device is used, across the
//! bridge (alpha piece 5). The rules are `bl_record`'s: the engine only says
//! what the device and the disk report, and does what comes back.

use crate::ffi::{BridgeAct, BridgeAround, BridgeDevice, BridgeSeen, BridgeWord};
use bl_record::device::{Keeper as Rule, Seen, Setup};
use bl_record::watch::{self, Around, What};
use bl_record::Live;

/// Keeps to the device that was chosen.
#[derive(Default)]
pub struct Keeper(Rule);

pub fn keeper_new() -> Box<Keeper> {
    Box::default()
}

fn setup(d: &BridgeDevice) -> Setup {
    Setup {
        driver: d.driver.clone(),
        input: d.input.clone(),
        output: d.output.clone(),
        rate: d.rate,
    }
}

impl Keeper {
    pub fn choose(&mut self, d: &BridgeDevice) {
        self.0.choose(setup(d));
    }

    pub fn waits(&self) -> bool {
        self.0.waits()
    }

    pub fn look(&mut self, now_ms: i64, seen: &BridgeSeen) -> BridgeAct {
        let act = self.0.look(
            now_ms,
            &Seen {
                open: setup(&seen.open),
                inputs: seen.inputs.clone(),
                outputs: seen.outputs.clone(),
                busy: seen.busy,
            },
        );
        BridgeAct {
            opens: act.open.is_some(),
            says: act.says,
        }
    }
}

/// `free` is -1 when nobody knows.
fn free(bytes: i64) -> Option<u64> {
    u64::try_from(bytes).ok()
}

pub fn recording_room(bytes: i64, rate: u32, channels: u32) -> String {
    watch::fits(free(bytes), rate, u64::from(channels))
}

pub fn has_slept(wall_ms: f64, heard_ms: f64) -> bool {
    watch::slept(wall_ms, heard_ms)
}

pub fn words(live: &Live, around: &BridgeAround) -> Vec<BridgeWord> {
    let all = watch::words(
        live,
        &Around {
            free: free(around.free),
            refused: around.refused,
            device: &around.device,
        },
    );
    let one = |w: watch::Word| {
        let (label, line) = match w.what {
            What::Refused => ("Open settings", "audio --allow"),
            _ => ("", ""),
        };
        BridgeWord {
            says: w.says,
            tells: w.tells,
            label: label.into(),
            line: line.into(),
        }
    };
    all.into_iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_record::LiveTrack;

    #[test]
    fn a_refused_microphone_is_said_with_the_button_that_opens_its_settings() {
        let live = Live {
            rate: 48_000,
            heard: 48_000 * 3,
            tracks: vec![LiveTrack {
                name: "Vox".into(),
                ..LiveTrack::default()
            }],
            ..Live::default()
        };
        let mut around = BridgeAround {
            free: -1,
            refused: true,
            device: "Desk".into(),
        };
        let said = words(&live, &around);
        assert_eq!(said.len(), 1);
        assert_eq!(said[0].line, "audio --allow");
        around.refused = false;
        let said = words(&live, &around);
        assert_eq!(said[0].says, "Nothing is coming in on \"Vox\"");
        assert!(said[0].line.is_empty() && said[0].tells.contains("Desk"));
    }

    #[test]
    fn a_disk_nobody_can_measure_promises_nothing() {
        assert_eq!(recording_room(-1, 48_000, 1), "");
        assert_eq!(recording_room(i64::MIN, 0, 0), "");
        assert!(recording_room(1 << 40, 48_000, 2).starts_with("Room for "));
    }

    #[test]
    fn a_device_thats_back_is_opened_again_through_the_bridge() {
        let desk = BridgeDevice {
            driver: "ASIO".into(),
            input: "Desk".into(),
            output: "Desk".into(),
            rate: 48_000,
        };
        let mut k = keeper_new();
        k.choose(&desk);
        let mut seen = BridgeSeen::default();
        assert!(k.look(0, &seen).says.contains("Desk was unplugged"));
        assert!(k.waits());
        seen.inputs = vec!["Desk".into()];
        seen.outputs = vec!["Desk".into()];
        assert!(!k.look(100, &seen).opens);
        assert!(k.look(1_200, &seen).opens);
        seen.open = desk;
        assert!(k.look(1_300, &seen).says.contains("back"));
        assert!(!k.waits());
    }
}
