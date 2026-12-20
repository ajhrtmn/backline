//! Whatever text surrounds them, the user's home folder, name and email never
//! survive redaction, and redaction never panics.

use bl_privacy::{redact_with, Identity};
use proptest::prelude::*;

/// `needle` in `hay`, not followed by another letter.
fn has_word(hay: &str, needle: &str) -> bool {
    hay.match_indices(needle)
        .any(|(i, _)| !hay[i + needle.len()..].starts_with(|c: char| c.is_alphanumeric()))
}

proptest! {
    #[test]
    fn secrets_never_survive(
        before in ".{0,30}",
        after in "[ ./\\\\:,()]{1}.{0,30}",
        user in "[a-z]{3,10}",
        slash in prop::bool::ANY,
    ) {
        let home = if slash { format!("C:/Users/{user}") } else { format!("C:\\Users\\{user}") };
        let id = Identity { home: Some(home.clone()), user: Some(user.clone()), machine: Some("RIG-01".into()) };
        let email = format!("{user}.x@example.com");
        let text = format!("{before} {home}{after} {email} RIG-01 by {user}{after}");
        let r = redact_with(&text, &id);
        prop_assert!(!r.to_ascii_lowercase().contains(&home.to_ascii_lowercase()), "{r}");
        prop_assert!(!r.contains(&email), "{r}");
        prop_assert!(!r.contains("RIG-01"), "{r}");
        // As a whole word: the stand-in "user" itself starts with "use".
        prop_assert!(!has_word(&r, &format!("by {user}")), "{r}");
    }

    #[test]
    fn any_text_and_identity_is_fine(text in ".{0,200}", home in ".{0,20}", user in ".{0,10}") {
        let id = Identity { home: Some(home), user: Some(user), machine: None };
        let _ = redact_with(&text, &id);
    }
}
