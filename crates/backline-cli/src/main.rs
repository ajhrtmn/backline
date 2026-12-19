//! `backline`: see `lib.rs`. This file only connects it to the terminal.

fn main() {
    bl_privacy::init_from_env();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let code = backline_cli::main_with(
        &args,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
        now_ms,
    );
    std::process::exit(code);
}
