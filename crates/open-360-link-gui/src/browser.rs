use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io, rc::Rc,
};

use egui::Context;
use serde::{de::DeserializeOwned, Serialize};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::{
    locale, preference_file::LocalPreference, settings, state::CameraAppState, theme, Insta360App,
};

pub(super) mod video;

thread_local! {
    static RUNNER: RefCell<Option<(eframe::WebRunner, Context)>> = const { RefCell::new(None) };
    static DEMO_CANVAS: RefCell<Option<HtmlCanvasElement>> = const { RefCell::new(None) };
    static SESSION: RefCell<HashMap<String, String>> = RefCell::default();
    static SITE_LIGHT: Cell<bool> = const { Cell::new(false) };
}

#[wasm_bindgen]
pub async fn start(
    canvas: HtmlCanvasElement,
    language: &str,
    light: bool,
    width: usize,
    height: usize,
    day: &[u8],
    night: &[u8],
) -> Result<(), JsValue> {
    locale::set_language(language);
    SITE_LIGHT.set(light);
    canvas.remove_attribute("data-compact")?;
    let day = video::DemoScene::new(width, height, day);
    let night = video::DemoScene::new(width, height, night);
    let context = Rc::new(RefCell::new(None));
    let app_context = Rc::clone(&context);
    let runner = eframe::WebRunner::new();
    let started = runner
        .start(
            canvas.clone(),
            eframe::WebOptions::default(),
            Box::new(move |cc| {
                theme::configure(&cc.egui_ctx);
                *app_context.borrow_mut() = Some(cc.egui_ctx.clone());
                let mut state = CameraAppState::load();
                state.appearance = settings::Appearance::load();
                state.format_preset = crate::formats::CaptureFormat::new(1920, 1080, 60);
                let mut app = Insta360App::disconnected(state);
                app.sync_device_info();
                app.connect_presets();
                app.video_engine.set_scenes(&cc.egui_ctx, &app.state, day, night);
                Ok(Box::new(app))
            }),
        )
        .await;
    if let Err(error) = started {
        runner.destroy();
        return Err(error);
    }
    let Some(ctx) = context.take() else {
        runner.destroy();
        return Err("The demo did not start.".into());
    };
    RUNNER.with_borrow_mut(|current| *current = Some((runner, ctx)));
    DEMO_CANVAS.with_borrow_mut(|current| *current = Some(canvas));
    Ok(())
}

#[wasm_bindgen]
pub fn set_language(language: &str) {
    locale::set_language(language);
    repaint();
}

#[wasm_bindgen]
pub fn set_site_theme(light: bool) {
    SITE_LIGHT.set(light);
    repaint();
}

#[wasm_bindgen]
pub fn frame_number() -> u64 {
    RUNNER.with_borrow(|runner| {
        runner
            .as_ref()
            .map_or(0, |(_, ctx)| ctx.cumulative_frame_nr())
    })
}

#[wasm_bindgen]
pub fn stop() {
    if let Some((runner, _)) = RUNNER.with(RefCell::take) {
        runner.destroy();
    }
    DEMO_CANVAS.with_borrow_mut(|canvas| *canvas = None);
}

pub(super) fn site_is_light() -> bool {
    SITE_LIGHT.get()
}

pub(super) fn set_compact(layout: Option<&str>) {
    DEMO_CANVAS.with_borrow(|canvas| {
        if let Some(canvas) = canvas {
            let _ = match layout {
                Some(layout) => canvas.set_attribute("data-compact", layout),
                None => canvas.remove_attribute("data-compact"),
            };
        }
    });
}

fn repaint() {
    RUNNER.with_borrow(|runner| {
        if let Some((_, ctx)) = runner {
            ctx.request_repaint();
        }
    });
}

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

pub(super) fn load<T: DeserializeOwned>(name: &str) -> Option<T> {
    let key = format!("open-360-link.demo.{name}");
    let json = SESSION
        .with_borrow(|session| session.get(&key).cloned())
        .or_else(|| local_storage()?.get_item(&key).ok().flatten())?;
    serde_json::from_str(&json).ok()
}

pub(super) fn save<T: Serialize>(name: &str, value: &T) -> io::Result<()> {
    let key = format!("open-360-link.demo.{name}");
    let json = serde_json::to_string(value)?;
    if let Some(storage) = local_storage() {
        if storage.set_item(&key, &json).is_ok() {
            SESSION.with_borrow_mut(|session| session.remove(&key));
            return Ok(());
        }
    }
    SESSION.with_borrow_mut(|session| session.insert(key, json));
    Ok(())
}

pub(super) mod startup {
    use egui::Context;

    use crate::{DiscoveredCamera, Insta360App};

    // The browser always has a simulator and has no physical discovery session.
    #[derive(Default)]
    pub(crate) struct Discovery;

    impl Discovery {
        pub(crate) fn cancel(&self) {}

        pub(crate) fn can_start(&self) -> bool {
            false
        }

        pub(crate) fn is_pending(&self) -> bool {
            false
        }

        pub(crate) fn timed_out(&self) -> bool {
            false
        }
    }

    impl Insta360App {
        pub(crate) fn discover_camera(&mut self, _: &Context, _: Option<DiscoveredCamera>) {}
    }
}
