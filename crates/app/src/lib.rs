//! Aplicación web de Vaivén: interfaz, multimedia y exportación.
#![cfg(target_arch = "wasm32")]

mod audio;
mod dom;
mod fonts;
mod gfx;
mod icons;
mod media;
mod raster;
mod stage;
mod state;
mod store;
mod timeline;
mod ui;
mod worker;

use wasm_bindgen::prelude::*;

/// Arranque en la ventana principal.
#[wasm_bindgen]
pub async fn start() -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    let bank = media::MediaBank::new().map_err(|e| JsValue::from_str(&e))?;
    state::install(state::App::new(bank));
    let ui = ui::build();
    let home = ui::home::build();
    if let Some(r) = dom::doc().get_element_by_id("app") {
        r.set_text_content(None);
        let _ = r.append_child(&home.0);
        let _ = r.append_child(&ui.editor.0);
    }
    state::app(|a| a.ui = Some(ui));
    ui::global_events();
    if let Err(e) = store::open().await {
        ui::toast(&format!("Sin almacenamiento local: los proyectos no se guardarán ({e})"));
    }
    for (n, b) in store::fonts().await {
        fonts::add_custom(&n, b);
    }
    ui::home::refresh().await;
    state::run_loop();
    // Pide que el navegador no descarte los proyectos ante falta de espacio.
    if let Ok(p) = dom::win().navigator().storage().persist() {
        let _ = dom::wait(p).await;
    }
    Ok(())
}

/// Mensajes que recibe el worker de exportación.
#[wasm_bindgen]
pub fn worker_message(d: JsValue) {
    worker::message(d)
}
#[wasm_bindgen]
pub fn worker_start() {
    console_error_panic_hook::set_once();
}
/// Instantánea del proyecto abierto, para diagnóstico y pruebas.
#[wasm_bindgen]
pub fn project_json() -> String {
    state::app(|a| serde_json::json!({
        "project": &*a.doc,
        "time": a.time,
        "playing": a.playing,
        "selection": a.sel,
        "shown": a.shown,
        "backend": a.gfx.as_ref().map_or("", |g| g.backend()),
        "passes": a.gfx.as_ref().map_or(0, |g| g.r.gpu.stats.get().passes),
        "cacheHits": a.gfx.as_ref().map_or(0, |g| g.r.gpu.stats.get().cache_hits),
        "gpuBytes": a.gfx.as_ref().map_or(0, |g| g.r.gpu.stats.get().bytes),
        "level": a.level,
        "audio": a.audio.buf.len(),
    }).to_string())
}
