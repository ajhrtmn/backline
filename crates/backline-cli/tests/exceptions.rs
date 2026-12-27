//! The exceptions in `deny.toml` go when what they're for has gone.

fn read(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Windows checks files out with its own line ends.
    std::fs::read_to_string(path.join(name))
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn the_zbus_exception_goes_when_zbus_is_mended() {
    let excepted = read("deny.toml").contains("RUSTSEC-2026-0724");
    let flawed = read("Cargo.lock").contains("name = \"zbus\"\nversion = \"5.");
    assert_eq!(
        excepted, flawed,
        "zbus isn't version 5 any more: take RUSTSEC-2026-0724 out of deny.toml"
    );
}
