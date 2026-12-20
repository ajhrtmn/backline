//! The canvas GUI in a native window. Under WSL it opens on the Windows
//! desktop through WSLg.
//!
//!   backline-ui [song.backline-web]   (default: ~/.local/share/backline/song.bin)
//!
//! The song is saved after every command, like the page does with localStorage.

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    use bl_web::Session;
    use bl_webui::App;
    use std::path::PathBuf;

    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| ".".into());
            home.join(".local/share/backline/song.bin")
        });
    let session = std::fs::read(&path)
        .ok()
        .and_then(|b| Session::load(&b).ok())
        .or_else(|| Session::demo().ok())
        .expect("a demo song opens");

    struct Shell {
        app: App,
        session: Session,
        path: PathBuf,
    }
    impl eframe::App for Shell {
        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            self.app.ui(ui, now, &mut self.session);
            if std::mem::take(&mut self.app.prefs_dirty) {
                let _ = std::fs::write(self.path.with_extension("prefs"), self.app.prefs());
            }
            if std::mem::take(&mut self.app.dirty) {
                if let Ok(bytes) = self.session.save() {
                    if let Some(dir) = self.path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    // Write then rename, so a crash never leaves half a song.
                    let tmp = self.path.with_extension("tmp");
                    if std::fs::write(&tmp, bytes).is_ok() {
                        let _ = std::fs::rename(&tmp, &self.path);
                    }
                }
            }
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Backline")
            .with_inner_size([1280.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Backline",
        options,
        Box::new(move |_cc| {
            let mut app = App::new(&session);
            if let Ok(p) = std::fs::read_to_string(path.with_extension("prefs")) {
                app.apply_prefs(&p);
            }
            Ok(Box::new(Shell { app, session, path }))
        }),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {}
