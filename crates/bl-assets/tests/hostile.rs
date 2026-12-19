//! Fuzz-style property tests: random and mutated input must never panic or
//! hang, and must either work or return an error. Run more cases with
//! `PROPTEST_CASES=100000 cargo test` (the nightly CI job does).

use bl_assets::bwf::{read_bext, write_bext, BextInfo};
use bl_assets::{safe_file_name, ProjectFolder, MANIFEST_FILE, PROJECT_DIR};
use proptest::prelude::*;
use std::fs;

/// A small valid WAV with optional extra chunks, to mutate.
fn wav(samples: &[i16], extra: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
    v.extend_from_slice(b"fmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    for x in [1u16, 1] {
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.extend_from_slice(&48_000u32.to_le_bytes());
    v.extend_from_slice(&96_000u32.to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    for (id, body) in extra {
        v.extend_from_slice(id);
        v.extend_from_slice(&(body.len() as u32).to_le_bytes());
        v.extend_from_slice(body);
        if body.len() % 2 == 1 {
            v.push(0);
        }
    }
    v.extend_from_slice(b"data");
    v.extend_from_slice(&((samples.len() * 2) as u32).to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    let n = (v.len() - 8) as u32;
    v[4..8].copy_from_slice(&n.to_le_bytes());
    v
}

fn data_chunk(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let start = at + 8;
        let end = start.checked_add(len)?.min(bytes.len());
        if &bytes[at..at + 4] == b"data" {
            return Some(bytes[start..end].to_vec());
        }
        at = start + len + (len & 1);
    }
    None
}

fn any_text() -> impl Strategy<Value = String> {
    prop_oneof![
        ".{0,300}",
        "[\\x00-\\x1f/\\\\:*?\"<>|. ]{0,40}",
        Just("CON".to_string()),
        Just("lpt9".to_string()),
        Just("é".repeat(200)),
        Just("🎸".repeat(100)),
    ]
}

proptest! {
    #[test]
    fn random_bytes_never_crash_the_bwf_reader(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.wav");
        fs::write(&p, &bytes).unwrap();
        let _ = read_bext(&p);
        let _ = write_bext(&p, &BextInfo::default());
    }

    #[test]
    fn mutated_wavs_never_crash_and_stamps_keep_audio(
        samples in proptest::collection::vec(any::<i16>(), 0..64),
        list in proptest::collection::vec(any::<u8>(), 0..33),
        flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..4),
        desc in any_text(),
        tr in any::<u64>(),
    ) {
        let mut bytes = wav(&samples, &[(*b"LIST", list)]);
        for (i, b) in &flips {
            let i = i.index(bytes.len());
            bytes[i] = *b;
        }
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.wav");
        fs::write(&p, &bytes).unwrap();
        let info = BextInfo { description: desc, originator: "Backline".into(), time_reference: tr, ..Default::default() };
        if write_bext(&p, &info).is_ok() {
            let after = fs::read(&p).unwrap();
            // The audio is untouched and the stamp reads back.
            prop_assert_eq!(data_chunk(&after), data_chunk(&bytes));
            let back = read_bext(&p).unwrap().unwrap();
            prop_assert_eq!(back.time_reference, tr);
            prop_assert!(back.description.len() <= 256);
            prop_assert!(info.description.starts_with(&back.description));
        } else {
            // A refused write leaves the file exactly as it was.
            prop_assert_eq!(fs::read(&p).unwrap(), bytes);
        }
        prop_assert!(!d.path().join("x.bwf.part").exists());
    }

    #[test]
    fn safe_file_names_are_always_safe(name in any_text()) {
        let s = safe_file_name(&name);
        prop_assert!(!s.is_empty());
        prop_assert!(s.chars().count() <= 120);
        prop_assert!(!s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']));
        prop_assert!(!s.chars().any(char::is_control));
        prop_assert!(!s.contains(['\u{202E}', '\u{200B}']), "invisible character in {:?}", s);
        prop_assert!(!s.ends_with(['.', ' ']) && !s.starts_with(' '));
        prop_assert!(s != "." && s != "..");
        let stem = s.split('.').next().unwrap();
        for r in ["CON", "PRN", "AUX", "NUL", "COM1", "LPT1", "LPT9"] {
            prop_assert!(!stem.eq_ignore_ascii_case(r), "{s:?} is reserved on Windows");
        }
    }

    #[test]
    fn random_manifests_never_crash_the_loader(json in prop_oneof![
        ".{0,400}",
        "\\{\"version\":[0-9]{1,3},\"assets\":\\{\"[a-z0-9]{1,4}\":\\{\"id\":\"[a-z0-9]{1,4}\",\"hash\":\"[0-9a-f]{0,70}\",\"path\":\"[A-Za-z ./\\\\:]{0,30}\",\"kind\":\"(audio|midi|sample|bounce|x)\",\"bytes\":[0-9]{1,20}\\}\\}\\}",
    ]) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("F.backline");
        ProjectFolder::create(&root).unwrap();
        fs::write(root.join(PROJECT_DIR).join(MANIFEST_FILE), &json).unwrap();
        if let Ok(f) = ProjectFolder::open(&root) {
            // Anything accepted stays inside the project.
            for a in f.manifest().assets.values() {
                prop_assert!(!a.path.split('/').any(|p| p == ".." || p.is_empty()));
                prop_assert!(f.abs_path(a).starts_with(&root));
            }
            let _ = f.verify();
        }
    }
}

#[test]
fn file_name_cases_found_by_fuzzing() {
    // The cut used to happen after trimming, leaving a trailing space.
    let long = format!("{}  x", "a".repeat(119));
    assert!(!safe_file_name(&long).ends_with(' '));
    assert_eq!(safe_file_name("CON.wav"), "CON_.wav");
    assert_eq!(safe_file_name("nul"), "nul_");
    assert_eq!(safe_file_name("evil\u{202E}vaw.exe"), "evil vaw.exe");
    assert_eq!(safe_file_name("a\u{200B}b"), "a b");
}
