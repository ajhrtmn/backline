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

/// A look's file that was chosen: its bytes come after the frame that asked.
type Came = std::rc::Rc<std::cell::RefCell<Vec<Vec<u8>>>>;

struct Shell(App, Session, Came);

/// A function or a value of an object the browser may not have.
fn field(of: &JsValue, name: &str) -> Option<JsValue> {
    let v = js_sys::Reflect::get(of, &name.into()).ok()?;
    (!v.is_undefined() && !v.is_null()).then_some(v)
}

fn call(of: &JsValue, name: &str, with: &JsValue) -> Option<JsValue> {
    let f: js_sys::Function = field(of, name)?.dyn_into().ok()?;
    f.call1(of, with).ok()
}

/// Pass a look on: the share sheet on a phone or a tablet, a download
/// anywhere else, and where the browser won't share a file like this.
fn share(name: &str, text: &str) -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let parts = js_sys::Array::of1(&text.into());
    let file = web_sys::File::new_with_str_sequence(&parts, name)?;
    let what = js_sys::Object::new();
    js_sys::Reflect::set(&what, &"files".into(), &js_sys::Array::of1(&file))?;
    let nav: JsValue = window.navigator().into();
    let by_touch = window
        .match_media("(pointer: coarse)")?
        .is_some_and(|m| m.matches());
    let can = by_touch && call(&nav, "canShare", &what).is_some_and(|v| v.is_truthy());
    let asked = can.then(|| call(&nav, "share", &what)).flatten();
    let Some(asked) = asked.and_then(|p| p.dyn_into::<js_sys::Promise>().ok()) else {
        return download(name, &file);
    };
    let name = name.to_owned();
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(e) = wasm_bindgen_futures::JsFuture::from(asked).await {
            // Closing the sheet is an answer too.
            let closed = field(&e, "name").is_some_and(|n| n == "AbortError");
            if !closed {
                let _ = download(&name, &file);
            }
        }
    });
    Ok(())
}

fn download(name: &str, file: &web_sys::File) -> Result<(), JsValue> {
    let page = web_sys::window().and_then(|w| w.document());
    let link = page.ok_or("no page")?.create_element("a")?;
    let link: web_sys::HtmlAnchorElement = link.dyn_into()?;
    let url = web_sys::Url::create_object_url_with_blob(file)?;
    link.set_href(&url);
    link.set_download(name);
    link.click();
    // The browser has taken it by then; the bytes are let go.
    let done = Closure::once_into_js(move || web_sys::Url::revoke_object_url(&url));
    let window = web_sys::window().ok_or("no window")?;
    window.set_timeout_with_callback_and_timeout_and_arguments_0(done.unchecked_ref(), 10_000)?;
    Ok(())
}

/// Read a file for the next frame, and no more of it than a look can be.
fn read(ctx: &egui::Context, came: &Came, file: &web_sys::File) {
    let most = crate::look::MOST_BYTES as f64 + 1.0;
    let Ok(some) = file.slice_with_f64_and_f64(0.0, most) else {
        return;
    };
    let (ctx, came) = (ctx.clone(), came.clone());
    wasm_bindgen_futures::spawn_local(async move {
        let read = wasm_bindgen_futures::JsFuture::from(some.array_buffer()).await;
        // Unreadable is as good as empty: refused in words.
        let bytes = read.map(|b| js_sys::Uint8Array::new(&b).to_vec());
        came.borrow_mut().push(bytes.unwrap_or_default());
        ctx.request_repaint();
    });
}

/// Ask for a look's file.
fn choose(ctx: &egui::Context, came: &Came) -> Result<(), JsValue> {
    let page = web_sys::window().and_then(|w| w.document());
    let input = page.ok_or("no page")?.create_element("input")?;
    let input: web_sys::HtmlInputElement = input.dyn_into()?;
    // No `accept`: phones grey out every ending they don't know.
    input.set_type("file");
    let (ctx, came, from) = (ctx.clone(), came.clone(), input.clone());
    let chosen = Closure::once_into_js(move || {
        if let Some(file) = from.files().and_then(|f| f.get(0)) {
            read(&ctx, &came, &file);
        }
    });
    input.set_onchange(Some(chosen.unchecked_ref()));
    input.click();
    Ok(())
}

impl Shell {
    /// Looks dropped, chosen and passed on.
    fn looks(&mut self, ctx: &egui::Context) {
        let app = &mut self.0;
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        // One look at a time: it changes the whole window.
        let files = dropped.iter().filter_map(|d| d.web_file());
        let look = files.into_iter().find(|f| crate::look::is_look(&f.name()));
        match look {
            Some(f) => read(ctx, &self.2, f),
            None if dropped.is_empty() => {}
            None => app.say("This page takes looks; recordings go in the app", true),
        }
        for b in self.2.take() {
            app.open_look(&b);
        }
        for f in app.take_look_files() {
            use crate::app::LookFile::*;
            let done = match f {
                Read(None) => choose(ctx, &self.2),
                Write { name, text, .. } => share(&crate::look::file_name(&name), &text),
                Read(Some(_)) => {
                    app.say("A page can't open files by name: use look.open", true);
                    Ok(())
                }
            };
            if done.is_err() {
                app.say("This browser wouldn't do that with a file", true);
            }
        }
        if app.look_waits() {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui, js_sys::Date::now() as i64, &mut self.1);
        self.looks(&ui.ctx().clone());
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
        "theme",
        "theme paper",
        "theme.tracks on",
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
                Ok(Box::new(Shell(app, song, Came::default())))
            }),
        )
        .await
}
