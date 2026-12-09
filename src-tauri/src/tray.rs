//! Menu-bar / tray icon, its popover window and the main window's lifecycle.
//!
//! macOS and Windows: a left click toggles the `tray` popover, a right click
//! opens the menu. Linux reports no tray clicks and shows the menu on any
//! click, so it gets no popover; its menu starts with today's spend instead.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use chrono::Local;
use tauri::image::Image;
use tauri::menu::{MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{
    AppHandle, Listener, Manager, Runtime, WebviewUrl, WebviewWindowBuilder, Window, WindowEvent,
};
use tauri_plugin_positioner::{Position, WindowExt};

use crate::badge::{self, Canvas};
use crate::cache;
use crate::cache::read::tray::{today, Clock};
use crate::error::{blocking, AppResult};
use crate::signals::{ATTENTION_CHANGED, DATA_CHANGED};
use crate::sync::Engine;

const MAIN: &str = "main";
const POPOVER: &str = "tray";
const OPEN_ID: &str = "tray-open";
const SYNC_ID: &str = "tray-sync";
const QUIT_ID: &str = "tray-quit";
/// A click on the icon blurs (and so hides) an open popover before the click
/// arrives; a click this soon after that hide must not reopen it.
const REOPEN_GUARD: Duration = Duration::from_millis(300);

/// When the popover was last hidden by losing focus.
#[derive(Default)]
struct Popover {
    blurred_at: Mutex<Option<Instant>>,
}

impl Popover {
    fn just_blurred(&self) -> bool {
        let at = self
            .blurred_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        at.is_some_and(|at| at.elapsed() < REOPEN_GUARD)
    }
}

/// Shows, unminimizes and focuses the main window.
pub fn show_main<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(MAIN) else {
        return Ok(());
    };
    window.show()?;
    window.unminimize()?;
    window.set_focus()
}

pub fn show_main_logged<R: Runtime>(app: &AppHandle<R>) {
    if let Err(err) = show_main(app) {
        log::warn!("could not show the main window: {err}");
    }
}

/// Used by the popover footer and its session rows.
#[tauri::command]
pub fn show_main_window<R: Runtime>(app: AppHandle<R>) -> AppResult<()> {
    Ok(show_main(&app)?)
}

/// Main window and popover hide instead of closing; the popover also hides
/// when it loses focus.
pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    let hide = match (window.label(), event) {
        (MAIN | POPOVER, WindowEvent::CloseRequested { api, .. }) => {
            api.prevent_close();
            true
        }
        (POPOVER, WindowEvent::Focused(false)) => {
            if let Some(popover) = window.try_state::<Popover>() {
                *popover
                    .blurred_at
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
            }
            true
        }
        _ => false,
    };
    if hide {
        if let Err(err) = window.hide() {
            log::warn!("could not hide the {} window: {err}", window.label());
        }
    }
}

fn toggle_popover<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(POPOVER) else {
        return Ok(());
    };
    if window.is_visible()? {
        return window.hide();
    }
    if app.state::<Popover>().just_blurred() {
        return Ok(());
    }
    window.move_window(if cfg!(target_os = "windows") {
        Position::TrayCenter
    } else {
        Position::TrayBottomCenter
    })?;
    window.show()?;
    window.set_focus()
}

fn on_icon_event<R: Runtime>(app: &AppHandle<R>, event: &TrayIconEvent) {
    tauri_plugin_positioner::on_tray_event(app, event);
    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
    } = event
    {
        if let Err(err) = toggle_popover(app) {
            log::warn!("could not toggle the tray popover: {err}");
        }
    }
}

fn on_menu_event<R: Runtime>(app: &AppHandle<R>, id: &str, engine: &Arc<Engine>) {
    match id {
        OPEN_ID => show_main_logged(app),
        SYNC_ID => {
            let engine = engine.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = engine.refresh_all().await {
                    log::warn!("sync from the tray failed ({})", err.kind());
                }
            });
        }
        QUIT_ID => app.exit(0),
        _ => {}
    }
}

/// The hidden popover; it loads `tray.html` once and is shown on demand.
fn create_popover<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let effects = if cfg!(target_os = "macos") {
        // Liquid Glass on macOS 26+, the Popover material on older releases.
        EffectsBuilder::new()
            .effects([Effect::LiquidGlassRegular, Effect::Popover])
            .radius(18.0)
            .state(EffectState::Active)
            .build()
    } else {
        EffectsBuilder::new().effect(Effect::Mica).build()
    };
    WebviewWindowBuilder::new(app, POPOVER, WebviewUrl::App("tray.html".into()))
        .title("Chronotile")
        .inner_size(340.0, 414.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .visible_on_all_workspaces(cfg!(target_os = "macos"))
        .focused(true)
        .effects(effects)
        .build()?;
    app.manage(Popover::default());
    Ok(())
}

/// Today's cost over every cached service (Linux menu only: the popover's
/// service selection lives in the webview).
async fn today_cost(engine: &Engine) -> AppResult<f64> {
    let cache = engine.cache();
    blocking(move || {
        let conn = cache.connect()?;
        let keys: Vec<String> = cache::cached_keys(&conn)?.into_iter().collect();
        let ids = cache::service_ids(&conn, &keys)?;
        Ok(today(&conn, &ids, Clock::local(Local::now()))?.cost)
    })
    .await
}

fn refresh_today<R: Runtime>(engine: Arc<Engine>, item: MenuItem<R>) {
    tauri::async_runtime::spawn(async move {
        let text = match today_cost(&engine).await {
            Ok(cost) => format!("Today: ${cost:.2}"),
            Err(err) => {
                log::warn!("today's cost for the tray menu failed ({})", err.kind());
                return;
            }
        };
        if let Err(err) = item.set_text(text) {
            log::warn!("could not update the tray menu: {err}");
        }
    });
}

/// The icon without a badge, kept to redraw the badge from.
struct BaseIcon {
    canvas: Canvas,
    template: bool,
}

/// Shows how many sessions wait on the user: a badge on the icon and the tooltip.
fn show_waiting<R: Runtime>(tray: &TrayIcon<R>, base: &BaseIcon, waiting: usize) {
    let icon = if waiting == 0 {
        Image::new_owned(
            base.canvas.rgba.clone(),
            base.canvas.width,
            base.canvas.height,
        )
    } else {
        let drawn = badge::draw(&base.canvas, waiting, base.template);
        Image::new_owned(drawn.rgba, drawn.width, drawn.height)
    };
    let tooltip = match waiting {
        0 => "Chronotile".to_string(),
        1 => "Chronotile: 1 session waiting for you".to_string(),
        n => format!("Chronotile: {n} sessions waiting for you"),
    };
    let shown = if base.template {
        tray.set_icon_templated(Some(icon))
    } else {
        tray.set_icon(Some(icon))
    };
    let result = shown.and_then(|()| tray.set_tooltip(Some(tooltip)));
    if let Err(err) = result {
        log::warn!("could not update the tray icon: {err}");
    }
}

/// Creates the tray icon and, except on Linux, the popover window.
pub fn setup<R: Runtime>(app: &AppHandle<R>, engine: Arc<Engine>) -> tauri::Result<()> {
    let today_item = if cfg!(target_os = "linux") {
        Some(MenuItemBuilder::new("Today: –").enabled(false).build(app)?)
    } else {
        None
    };
    let mut menu = MenuBuilder::new(app);
    if let Some(item) = &today_item {
        menu = menu.item(item).separator();
    }
    let menu = menu
        .text(OPEN_ID, "Open Chronotile")
        .text(SYNC_ID, "Sync now")
        .separator()
        .text(QUIT_ID, "Quit Chronotile")
        .build()?;
    let template = cfg!(target_os = "macos");
    let icon = if template {
        Some(tauri::include_image!("icons/tray-template.png"))
    } else {
        app.default_window_icon().cloned()
    };
    let base = icon.as_ref().map(|icon| BaseIcon {
        canvas: Canvas {
            rgba: icon.rgba().to_vec(),
            width: icon.width(),
            height: icon.height(),
        },
        template,
    });
    let builder = match icon {
        Some(icon) if template => TrayIconBuilder::new().icon_templated(icon),
        Some(icon) => TrayIconBuilder::new().icon(icon),
        None => TrayIconBuilder::new(),
    };
    let menu_engine = engine.clone();
    let tray = builder
        .tooltip("Chronotile")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| on_menu_event(app, event.id().as_ref(), &menu_engine))
        .on_tray_icon_event(|tray, event| on_icon_event(tray.app_handle(), &event))
        .build(app)?;
    if let Some(base) = base {
        let attention = engine.attention();
        let shown = Mutex::new(0);
        app.listen(ATTENTION_CHANGED, move |_| {
            let waiting = attention.waiting();
            let mut last = shown.lock().unwrap_or_else(PoisonError::into_inner);
            if *last != waiting {
                *last = waiting;
                show_waiting(&tray, &base, waiting);
            }
        });
    }
    match today_item {
        // Linux: no popover, the menu shows today's spend instead.
        Some(item) => {
            refresh_today(engine.clone(), item.clone());
            app.listen(DATA_CHANGED, move |_| {
                refresh_today(engine.clone(), item.clone())
            });
            Ok(())
        }
        None => create_popover(app),
    }
}
