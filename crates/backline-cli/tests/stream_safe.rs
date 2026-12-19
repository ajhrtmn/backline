//! `--stream-safe` hides paths, names and emails in everything printed.
//! Its own test file: stream-safe mode is a process-wide switch.

use backline_cli::{main_with, FAILED, OK};

#[test]
fn nothing_identifying_is_printed() {
    let d = tempfile::tempdir().unwrap();
    let song = d.path().join("Live.backline");
    let song = song.to_str().unwrap();
    let full = std::path::Path::new(song)
        .parent()
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    let run = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let (mut o, mut e) = (Vec::new(), Vec::new());
        let code = main_with(&args, &mut &b""[..], &mut o, &mut e, 0);
        (
            code,
            String::from_utf8(o).unwrap() + &String::from_utf8(e).unwrap(),
        )
    };
    let (code, text) = run(&["--stream-safe", "new", song]);
    assert_eq!(code, OK, "{text}");
    assert!(
        text.contains("…/") && !text.replace('\\', "/").contains(&full),
        "{text}"
    );
    let (_, text) = run(&["--stream-safe", "info", song]);
    assert!(!text.replace('\\', "/").contains(&full), "{text}");
    let (code, text) = run(&[
        "--stream-safe",
        "run",
        song,
        "song.title",
        "mail me at someone@example.com",
    ]);
    assert_eq!(code, OK);
    assert!(
        text.contains("[email]") && !text.contains("someone@example.com"),
        "{text}"
    );
    // Errors from the OS carry full paths; they're hidden too.
    let missing = format!("{}/nope.txt", full);
    let (code, text) = run(&["--stream-safe", "script", song, &missing]);
    assert_eq!(code, FAILED);
    if let Some(user) = std::env::var("USERNAME")
        .ok()
        .or_else(|| std::env::var("USER").ok())
    {
        if user.len() >= 3 && full.contains(&user) {
            assert!(!text.contains(&user), "{text}");
        }
    }
}
