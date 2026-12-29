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
        own_frame: bool,
    }
    impl eframe::App for Shell {
        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            frame::show(ui, &mut self.app, self.own_frame);
            self.app.ui(ui, now, &mut self.session);
            if !self.app.take_look_files().is_empty() {
                self.app
                    .say("Looks go in and out in the app and on the page", true);
            }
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

    let own_frame = frame::needed();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Backline")
            .with_inner_size([1280.0, 800.0])
            .with_decorations(!own_frame),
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
            Ok(Box::new(Shell {
                app,
                session,
                path,
                own_frame,
            }))
        }),
    )
}

/// The menu bar. Under WSLg it's the title bar too, with edges of our own:
/// WSLg's display server crashes (taking every WSL window with it) when a
/// window that draws its borders the usual Wayland way is resized
/// (WSLg 1.0.79, Dec 22, 2026).
#[cfg(not(target_arch = "wasm32"))]
mod frame {
    use egui::{vec2, CursorIcon, Id, ResizeDirection as Dir, Sense, ViewportCommand};

    /// How close to an edge the pointer resizes instead of clicking.
    const GRIP: f32 = 5.0;

    pub fn needed() -> bool {
        let set = |k| std::env::var_os(k).is_some_and(|v| !v.is_empty());
        set("WAYLAND_DISPLAY") && std::path::Path::new("/mnt/wslg").is_dir()
    }

    pub fn show(root: &mut egui::Ui, app: &mut bl_webui::App, own: bool) {
        let ctx = root.ctx().clone();
        let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        egui::Panel::top("window-frame").show(root, |ui| {
            if !own {
                ui.horizontal(|ui| {
                    if app.menus(ui) {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
                return;
            }
            let bar = ui.interact(
                ui.max_rect(),
                Id::unique("window-bar"),
                Sense::click_and_drag(),
            );
            if bar.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
            } else if bar.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            ui.horizontal(|ui| {
                if app.menus(ui) {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Close").clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    if ui
                        .small_button(if max { "Restore" } else { "Maximize" })
                        .clicked()
                    {
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
                    }
                    if ui.small_button("Minimize").clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                    }
                });
            });
        });
        if own && !max {
            edges(&ctx);
        }
    }

    /// Thin strips over everything along the edges, corners last (on top).
    fn edges(ctx: &egui::Context) {
        let r = ctx.content_rect();
        let (w, h, g) = (r.width(), r.height(), GRIP);
        for (dir, at, size, cursor) in [
            (
                Dir::North,
                vec2(0.0, 0.0),
                vec2(w, g),
                CursorIcon::ResizeVertical,
            ),
            (
                Dir::South,
                vec2(0.0, h - g),
                vec2(w, g),
                CursorIcon::ResizeVertical,
            ),
            (
                Dir::West,
                vec2(0.0, 0.0),
                vec2(g, h),
                CursorIcon::ResizeHorizontal,
            ),
            (
                Dir::East,
                vec2(w - g, 0.0),
                vec2(g, h),
                CursorIcon::ResizeHorizontal,
            ),
            (
                Dir::NorthWest,
                vec2(0.0, 0.0),
                vec2(g, g) * 2.0,
                CursorIcon::ResizeNwSe,
            ),
            (
                Dir::NorthEast,
                vec2(w - g * 2.0, 0.0),
                vec2(g, g) * 2.0,
                CursorIcon::ResizeNeSw,
            ),
            (
                Dir::SouthWest,
                vec2(0.0, h - g * 2.0),
                vec2(g, g) * 2.0,
                CursorIcon::ResizeNeSw,
            ),
            (
                Dir::SouthEast,
                vec2(w - g * 2.0, h - g * 2.0),
                vec2(g, g) * 2.0,
                CursorIcon::ResizeNwSe,
            ),
        ] {
            egui::Area::new(Id::unique(("window-edge", format!("{dir:?}"))))
                .order(egui::Order::Foreground)
                .fixed_pos(r.min + at)
                .constrain(false)
                .show(ctx, |ui| {
                    let e = ui
                        .allocate_response(size, Sense::drag())
                        .on_hover_cursor(cursor);
                    if e.drag_started() {
                        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
                    }
                });
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}
