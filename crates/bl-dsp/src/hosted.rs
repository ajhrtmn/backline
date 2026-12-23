//! Stock plugins Backline lists but doesn't run itself: Tracktion's own
//! effects, which the engine makes (plan §2k tier 1), and the Stripline
//! slot, a separate plugin under its own licence that the engine loads
//! when it is installed (tier 3). Their settings are described here so the
//! commands, the inspector and the engine agree on ids, ranges and laws.
//! A setting's id is the engine plugin's own state property, so the engine
//! sets it by name.

use crate::{p, Host, Law, PluginSpec};

pub(crate) const EQ: PluginSpec = PluginSpec {
    kind: "eq",
    name: "EQ",
    group: "EQ",
    summary: "Four bands: low and high shelves, two bells",
    generator: false,
    host: Host::Engine("4bandEq"),
    params: &[
        p("loFreq", "Low freq", 20.0, 2_000.0, 80.0, "Hz", Law::Log),
        p("loGain", "Low gain", -20.0, 20.0, 0.0, "dB", Law::Linear),
        p("loQ", "Low Q", 0.1, 4.0, 0.5, "", Law::Log),
        p(
            "midFreq1",
            "Bell 1 freq",
            40.0,
            16_000.0,
            3_000.0,
            "Hz",
            Law::Log,
        ),
        p(
            "midGain1",
            "Bell 1 gain",
            -20.0,
            20.0,
            0.0,
            "dB",
            Law::Linear,
        ),
        p("midQ1", "Bell 1 Q", 0.1, 4.0, 0.5, "", Law::Log),
        p(
            "midFreq2",
            "Bell 2 freq",
            40.0,
            16_000.0,
            5_000.0,
            "Hz",
            Law::Log,
        ),
        p(
            "midGain2",
            "Bell 2 gain",
            -20.0,
            20.0,
            0.0,
            "dB",
            Law::Linear,
        ),
        p("midQ2", "Bell 2 Q", 0.1, 4.0, 0.5, "", Law::Log),
        p(
            "hiFreq",
            "High freq",
            1_000.0,
            20_000.0,
            17_000.0,
            "Hz",
            Law::Log,
        ),
        p("hiGain", "High gain", -20.0, 20.0, 0.0, "dB", Law::Linear),
        p("hiQ", "High Q", 0.1, 4.0, 0.5, "", Law::Log),
        p("phaseInvert", "Invert", 0.0, 1.0, 0.0, "", Law::Switch),
    ],
};

pub(crate) const REVERB: PluginSpec = PluginSpec {
    kind: "reverb",
    name: "Reverb",
    group: "Space",
    summary: "A simple algorithmic room, with freeze",
    generator: false,
    host: Host::Engine("reverb"),
    params: &[
        p("roomSize", "Size", 0.0, 1.0, 0.3, "", Law::Linear),
        p("damp", "Damping", 0.0, 1.0, 0.5, "", Law::Linear),
        p("wet", "Wet", 0.0, 1.0, 0.15, "", Law::Linear),
        p("dry", "Dry", 0.0, 1.0, 0.5, "", Law::Linear),
        p("width", "Width", 0.0, 1.0, 1.0, "", Law::Linear),
        p("mode", "Freeze", 0.0, 1.0, 0.0, "", Law::Switch),
    ],
};

pub(crate) const DELAY: PluginSpec = PluginSpec {
    kind: "delay",
    name: "Delay",
    group: "Space",
    summary: "A single tap with feedback",
    generator: false,
    host: Host::Engine("delay"),
    params: &[
        p("length", "Time", 1.0, 2_000.0, 150.0, "ms", Law::Log),
        p("feedback", "Feedback", -30.0, 0.0, -6.0, "dB", Law::Linear),
        p("mix", "Mix", 0.0, 1.0, 0.3, "", Law::Linear),
    ],
};

pub(crate) const CHORUS: PluginSpec = PluginSpec {
    kind: "chorus",
    name: "Chorus",
    group: "Modulation",
    summary: "A modulated short delay for width and shimmer",
    generator: false,
    host: Host::Engine("chorus"),
    params: &[
        p("depthMs", "Depth", 0.1, 20.0, 3.0, "ms", Law::Log),
        p("speedHz", "Rate", 0.05, 10.0, 1.0, "Hz", Law::Log),
        p("width", "Width", 0.0, 1.0, 0.5, "", Law::Linear),
        p("mixProportion", "Mix", 0.0, 1.0, 0.5, "", Law::Linear),
    ],
};

pub(crate) const PHASER: PluginSpec = PluginSpec {
    kind: "phaser",
    name: "Phaser",
    group: "Modulation",
    summary: "Sweeping notches",
    generator: false,
    host: Host::Engine("phaser"),
    params: &[
        p("depth", "Depth", 1.0, 12.0, 5.0, "", Law::Linear),
        p("rate", "Rate", 0.05, 5.0, 0.4, "Hz", Law::Log),
        p("feedback", "Feedback", 0.0, 0.95, 0.5, "", Law::Linear),
    ],
};

pub(crate) const PITCH: PluginSpec = PluginSpec {
    kind: "pitch",
    name: "Pitch shift",
    group: "Pitch",
    summary: "Moves the pitch without changing the length",
    generator: false,
    host: Host::Engine("pitchShifter"),
    params: &[p(
        "semitonesUp",
        "Semitones",
        -24.0,
        24.0,
        0.0,
        "st",
        Law::Linear,
    )],
};

/// The name an engine effect has for one of its settings where it follows a
/// lane; the settings' own ids are what it saves them as. Airwindows' are
/// known by their order instead. tests/cpp checks that each is there and
/// moves the setting it says.
pub fn engine_setting(kind: &str, id: &str) -> Option<&'static str> {
    Some(match (kind, id) {
        ("eq", "loFreq") => "Low-pass freq",
        ("eq", "loGain") => "Low-pass gain",
        ("eq", "loQ") => "Low-pass Q",
        ("eq", "midFreq1") => "Mid freq 1",
        ("eq", "midGain1") => "Mid gain 1",
        ("eq", "midQ1") => "Mid Q 1",
        ("eq", "midFreq2") => "Mid freq 2",
        ("eq", "midGain2") => "Mid gain 2",
        ("eq", "midQ2") => "Mid Q 2",
        ("eq", "hiFreq") => "High-pass freq",
        ("eq", "hiGain") => "High-pass gain",
        ("eq", "hiQ") => "High-pass Q",
        ("reverb", "roomSize") => "room size",
        ("reverb", "damp") => "damping",
        ("reverb", "wet") => "wet level",
        ("reverb", "dry") => "dry level",
        ("delay", "mix") => "mix proportion",
        ("pitch", "semitonesUp") => "semitones up",
        // The ones Backline adds (cmake/TracktionFixes.cmake) and the rest
        // have the id itself.
        ("eq" | "reverb" | "delay" | "chorus" | "phaser" | "pitch", id) => {
            let spec = crate::spec(kind)?;
            spec.param(id)?.1.id
        }
        _ => return None,
    })
}

/// Stripline, AJ's channel strip: a separate plugin with its own licence,
/// never compiled in (CLAUDE.md). Its settings live in the plugin.
pub(crate) const STRIPLINE: PluginSpec = PluginSpec {
    kind: "stripline",
    name: "Stripline",
    group: "Channel strip",
    summary: "The Stripline channel strip; loads when it's installed",
    generator: false,
    host: Host::External("Stripline"),
    params: &[],
};

/// Plugins installed on the computer (third-party), kept in songs by an id
/// people can read and that is the same on every computer: `ext:` then the
/// format and the plugin's name, e.g. `ext:VST3:Surge XT`. (Scan ids carry
/// file hashes that differ between machines, so collaborators wouldn't match.)
pub const HOSTED_PREFIX: &str = "ext:";
const MAX_FORMAT: usize = 16;
const MAX_NAME: usize = 100;

/// A hosted plugin's format and name, from its stored kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostedId<'a> {
    pub format: &'a str,
    pub name: &'a str,
}

/// The format and name in `ext:<format>:<name>`, if `kind` is well formed.
pub fn hosted_id(kind: &str) -> Option<HostedId<'_>> {
    let rest = kind.strip_prefix(HOSTED_PREFIX)?;
    let (format, name) = rest.split_once(':')?;
    let name = name.trim();
    let ok_format = !format.is_empty()
        && format.len() <= MAX_FORMAT
        && format.chars().all(|c| c.is_ascii_alphanumeric());
    let ok_name =
        !name.is_empty() && name.chars().count() <= MAX_NAME && !name.chars().any(char::is_control);
    (ok_format && ok_name).then_some(HostedId { format, name })
}

/// The stored kind for an installed plugin, if its format and name are usable.
pub fn hosted_kind(format: &str, name: &str) -> Option<String> {
    let k = format!("{HOSTED_PREFIX}{}:{}", format.trim(), name.trim());
    if hosted_id(&k).is_some() {
        Some(k)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_ids_are_readable_and_checked() {
        let id = hosted_id("ext:VST3:Surge XT").unwrap();
        assert_eq!((id.format, id.name), ("VST3", "Surge XT"));
        assert_eq!(hosted_id("ext:AudioUnit:A: B").unwrap().name, "A: B");
        for bad in [
            "synth",
            "ext:",
            "ext:VST3",
            "ext::x",
            "ext:VST3: ",
            "ext:V S:x",
            "ext:VST3:a\u{0}b",
        ] {
            assert_eq!(hosted_id(bad), None, "{bad:?}");
        }
        assert_eq!(
            hosted_kind(" CLAP ", " Odin "),
            Some("ext:CLAP:Odin".into())
        );
        assert_eq!(hosted_kind("VST3", &"x".repeat(101)), None);
    }
}
