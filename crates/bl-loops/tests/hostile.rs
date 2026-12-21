//! Nothing a file or a file name says may panic, hang or get through
//! unchecked.

use bl_loops::{chunks, names, Facts};
use proptest::prelude::*;
use std::io::Cursor;

fn sane(f: &Facts) {
    if let Some(t) = f.tempo {
        assert!((bl_loops::TEMPO_MIN..=bl_loops::TEMPO_MAX).contains(&t));
    }
    if let Some(k) = f.key {
        assert!(k.tonic < 12);
    }
    assert!(f.tags.len() <= bl_loops::MAX_TAGS);
    assert!(f
        .tags
        .iter()
        .all(|t| !t.is_empty() && !t.chars().any(char::is_control)));
}

proptest! {
    #[test]
    fn any_bytes_read_as_facts_or_as_nothing(
        head in prop_oneof![
            Just(&b"RIFF\0\0\0\0WAVE"[..]),
            Just(&b"FORM\0\0\0\0AIFF"[..]),
            Just(&b"caff\0\x01\0\0"[..]),
            Just(&b""[..]),
        ],
        id in prop_oneof![
            Just(*b"acid"), Just(*b"basc"), Just(*b"cate"), Just(*b"info"), Just(*b"uuid"),
        ],
        size in any::<u32>(),
        small in any::<bool>(),
        body in prop::collection::vec(any::<u8>(), 0..400),
        seconds in any::<f64>(),
    ) {
        let mut v = head.to_vec();
        for _ in 0..2 {
            v.extend(id);
            v.extend(if small { (body.len() as u32).to_be_bytes() } else { size.to_be_bytes() });
            v.extend(&body);
        }
        sane(&chunks::facts(&mut Cursor::new(v)).settled(seconds));
    }

    #[test]
    fn any_name_reads_calmly(name in ".{0,300}", seconds in any::<f64>()) {
        sane(&names::facts(&name).settled(seconds));
    }

    #[test]
    fn near_misses_of_real_names_read_calmly(
        name in "[A-Ga-g][#b♯♭]?(m|min|maj|M)?[ _-]?[0-9]{0,6}(bpm)?[ _-]?(loop|one shot|minor)?"
    ) {
        sane(&names::facts(&name).settled(4.0));
    }
}
