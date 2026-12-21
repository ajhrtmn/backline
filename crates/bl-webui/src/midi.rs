//! MIDI inputs in the window (M4): the devices this computer has, which are
//! switched on, and the switches the user asked for, for the shell to apply
//! to the engine. Device names come from the shell and are untrusted text:
//! the list is capped and names are cut before they're shown. Which devices
//! are on is the computer's setting, never the song's.

/// Most devices listed; more are left out.
pub const MAX_DEVICES: usize = 64;
const MAX_NAME: usize = 80;
/// Most switches kept for the shell between frames.
const MAX_REQUESTS: usize = 64;

#[derive(Debug, Default)]
pub struct MidiInputs {
    devices: Vec<(String, bool)>,
    requests: Vec<(u16, bool)>,
}

impl MidiInputs {
    /// The shell's list of MIDI inputs and whether each is on.
    pub fn set_devices(&mut self, devices: impl IntoIterator<Item = (String, bool)>) {
        self.devices = devices
            .into_iter()
            .take(MAX_DEVICES)
            .map(|(n, on)| {
                let clean: String = n
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_NAME)
                    .collect();
                (
                    if clean.trim().is_empty() {
                        "MIDI input".into()
                    } else {
                        clean
                    },
                    on,
                )
            })
            .collect();
    }

    pub fn devices(&self) -> &[(String, bool)] {
        &self.devices
    }

    /// How many are on, for the inspector ("MIDI in · 2 devices").
    pub fn on_count(&self) -> usize {
        self.devices.iter().filter(|d| d.1).count()
    }

    /// `midi.inputs`: the numbered list.
    pub fn list(&self) -> String {
        if self.devices.is_empty() {
            return "No MIDI inputs found on this computer".into();
        }
        self.devices
            .iter()
            .enumerate()
            .map(|(i, (n, on))| format!("{} {n}: {}", i + 1, if *on { "on" } else { "off" }))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// `midi.input <n|all> [on|off]`: switch one device (1-based) or all
    /// (`None`); with no on/off, flip it. The answer, or why not.
    pub fn switch(&mut self, device: Option<u16>, on: Option<bool>) -> Result<String, String> {
        if self.devices.is_empty() {
            return Err("No MIDI inputs found on this computer".into());
        }
        if self.requests.len() >= MAX_REQUESTS {
            return Err("Still switching MIDI inputs; try again in a moment".into());
        }
        match device {
            None => {
                let on = on.unwrap_or(self.on_count() < self.devices.len());
                for d in &mut self.devices {
                    d.1 = on;
                }
                self.requests.push((0, on));
                Ok(format!("All MIDI inputs {}", if on { "on" } else { "off" }))
            }
            Some(n) => {
                let i = usize::from(n)
                    .checked_sub(1)
                    .filter(|i| *i < self.devices.len());
                let Some(i) = i else {
                    return Err(format!(
                        "There's no MIDI input {n}; midi.inputs lists {}",
                        self.devices.len()
                    ));
                };
                let d = &mut self.devices[i];
                d.1 = on.unwrap_or(!d.1);
                self.requests.push((n, d.1));
                Ok(format!(
                    "MIDI input {n} ({}) {}",
                    d.0,
                    if d.1 { "on" } else { "off" }
                ))
            }
        }
    }

    /// Switches for the shell, oldest first: (device 1-based, 0 = all; on).
    pub fn take_requests(&mut self) -> Vec<(u16, bool)> {
        std::mem::take(&mut self.requests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_inputs_queues_requests_and_answers() {
        let mut m = MidiInputs::default();
        assert!(m.switch(None, Some(true)).is_err(), "none yet");
        m.set_devices([("Keys\u{7}".to_string(), false), (" ".into(), true)]);
        assert_eq!(m.devices()[0].0, "Keys", "control characters dropped");
        assert_eq!(m.devices()[1].0, "MIDI input", "blank named");
        assert!(m.switch(Some(1), None).unwrap().contains("Keys) on"));
        assert!(m.switch(Some(3), None).is_err());
        assert!(m.switch(Some(0), None).is_err());
        assert_eq!(m.switch(None, None).unwrap(), "All MIDI inputs off");
        assert_eq!(m.take_requests(), [(1, true), (0, false)]);
        assert!(m.list().contains("2 MIDI input: off"));
        m.set_devices((0..500).map(|i| ("x".repeat(500 + i), true)));
        assert_eq!(m.devices().len(), MAX_DEVICES);
        assert!(m.devices()[0].0.chars().count() <= MAX_NAME);
        for _ in 0..MAX_REQUESTS {
            m.switch(Some(1), None).unwrap();
        }
        assert!(m.switch(Some(1), None).is_err(), "bounded");
    }
}
