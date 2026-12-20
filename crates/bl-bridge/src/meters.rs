//! Smart meters across the bridge: the engine's meter plugins feed a
//! `MeterBank` on the audio thread (`rt_meter`), and the GUI reads it.

use crate::ffi::MeterReading;

pub struct MeterBank(bl_meters::MeterBank);

/// Longest block the audio thread may hand over at once (more is ignored).
const MAX_FRAMES: u32 = 1 << 16;

pub fn meter_bank_new(slots: u32) -> Box<MeterBank> {
    Box::new(MeterBank(bl_meters::MeterBank::new(slots as usize)))
}

impl MeterBank {
    pub fn slot_count(&self) -> u32 {
        self.0.len() as u32
    }

    pub fn prepare_slot(&self, slot: u32, rate: f64, channels: u32, true_peak: bool) {
        self.0
            .prepare(slot as usize, rate, channels as usize, true_peak);
    }

    /// # Safety
    /// `left` (and `right`, unless null) must point at `frames` readable
    /// samples for the duration of the call.
    pub unsafe fn rt_meter(&self, slot: u32, left: *const f32, right: *const f32, frames: u32) {
        if left.is_null() || frames == 0 || frames > MAX_FRAMES {
            return;
        }
        let n = frames as usize;
        // SAFETY: the caller promises `frames` readable samples behind each pointer.
        let l = unsafe { std::slice::from_raw_parts(left, n) };
        if right.is_null() {
            self.0.process(slot as usize, &[l]);
        } else {
            let r = unsafe { std::slice::from_raw_parts(right, n) };
            self.0.process(slot as usize, &[l, r]);
        }
    }

    pub fn reading(&self, slot: u32) -> MeterReading {
        match self.0.reading(slot as usize) {
            Some(r) => MeterReading {
                live: true,
                peak_db: r.peak_db,
                peak_hold_db: r.peak_hold_db,
                rms_db: r.rms_db,
                true_peak_db: r.true_peak_db,
                true_peak_max_db: r.true_peak_max_db,
                momentary_lufs: r.momentary_lufs,
                short_term_lufs: r.short_term_lufs,
                integrated_lufs: r.integrated_lufs,
                range_lu: r.range_lu,
            },
            None => {
                let f = bl_meters::FLOOR_DB;
                MeterReading {
                    live: false,
                    peak_db: f,
                    peak_hold_db: f,
                    rms_db: f,
                    true_peak_db: f,
                    true_peak_max_db: f,
                    momentary_lufs: f,
                    short_term_lufs: f,
                    integrated_lufs: f,
                    range_lu: 0.0,
                }
            }
        }
    }

    pub fn reset_all(&self) {
        self.0.reset_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_from_the_engine_show_up_as_readings() {
        let bank = meter_bank_new(2);
        bank.prepare_slot(1, 48_000.0, 2, true);
        let x: Vec<f32> = (0..480).map(|i| 0.5 * (i as f32 * 0.1).sin()).collect();
        for _ in 0..100 {
            unsafe { bank.rt_meter(1, x.as_ptr(), x.as_ptr(), x.len() as u32) };
        }
        let r = bank.reading(1);
        assert!(r.live && (r.peak_db + 6.0).abs() < 0.3, "{r:?}");
        assert!(!bank.reading(0).live);
    }

    #[test]
    fn bad_blocks_are_ignored() {
        let bank = meter_bank_new(1);
        bank.prepare_slot(0, 48_000.0, 2, false);
        let x = [0.5f32; 8];
        unsafe {
            bank.rt_meter(0, std::ptr::null(), x.as_ptr(), 8);
            bank.rt_meter(0, x.as_ptr(), std::ptr::null(), 0);
            bank.rt_meter(0, x.as_ptr(), std::ptr::null(), MAX_FRAMES + 1);
            bank.rt_meter(5, x.as_ptr(), x.as_ptr(), 8);
            bank.rt_meter(0, x.as_ptr(), std::ptr::null(), 8); // mono is fine
        }
        assert!(!bank.reading(9).live);
    }
}
