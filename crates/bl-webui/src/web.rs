//! The browser shell: start egui on the page's canvas, keep the song in
//! localStorage, and stamp commands with the browser clock.

use crate::App;
use base64::Engine as _;
use bl_web::Session;
use wasm_bindgen::prelude::*;

const KEY: &str = "backline.song.v2";
const PREFS: &str = "backline.prefs.v1";

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn load() -> Session {
    let saved = storage()
        .and_then(|s| s.get_item(KEY).ok().flatten())
        .and_then(|b64| base64::engine::general_purpose::STANDARD.decode(b64).ok())
        .and_then(|bytes| Session::load(&bytes).ok());
    saved
        .or_else(|| Session::demo().ok())
        .unwrap_or_else(|| Session::empty().expect("an empty song opens"))
}

struct Shell(App, Session);

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui, js_sys::Date::now() as i64, &mut self.1);
        if std::mem::take(&mut self.0.prefs_dirty) {
            if let Some(s) = storage() {
                let _ = s.set_item(PREFS, &self.0.prefs());
            }
        }
        if std::mem::take(&mut self.0.dirty) {
            if let (Some(s), Ok(bytes)) = (storage(), self.1.save()) {
                let _ = s.set_item(
                    KEY,
                    &base64::engine::general_purpose::STANDARD.encode(bytes),
                );
            }
        }
    }
}

/// Called by the web smoke test: start the GUI on the demo song and draw
/// it without a canvas, commands included. What only breaks in a browser
/// (a clock, a thread) stops it here instead of on the page. Returns how
/// many shapes the last frame drew.
#[wasm_bindgen]
pub fn self_test() -> usize {
    let mut song = Session::demo().expect("the demo song opens");
    let mut app = App::new(&song);
    let ctx = egui::Context::default();
    let mut shapes = 0;
    for line in [
        "budget",
        "explain compressor.ratio",
        "settings on",
        "roll on",
    ] {
        app.run(&mut song, line, 0);
        for tab in [crate::app::View::Tracks, crate::app::View::Mixer] {
            app.tab = tab;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, 0, &mut song));
            out.textures_delta.clear();
            shapes = out.shapes.len();
        }
    }
    shapes
}

/// Called by the page: draw Backline on the canvas with this id.
#[wasm_bindgen]
pub async fn start(canvas_id: String) -> Result<(), JsValue> {
    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(&canvas_id))
        .ok_or_else(|| JsValue::from_str("no canvas"))?
        .dyn_into::<web_sys::HtmlCanvasElement>()?;
    eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(|_cc| {
                let song = load();
                let mut app = App::new(&song);
                if let Some(p) = storage().and_then(|s| s.get_item(PREFS).ok().flatten()) {
                    app.apply_prefs(&p);
                }
                Ok(Box::new(Shell(app, song)))
            }),
        )
        .await
}
