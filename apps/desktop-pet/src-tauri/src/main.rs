#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, Window,
};

struct PetHitState {
    /// Normalized `[x_min, y_min, x_max, y_max]` interactive hit-test region in `[0.0..=1.0]` window coordinates.
    hit_rect: [f64; 4],
    drag_active: bool,
    click_through_enabled: bool,
    last_ignored: bool,
}

impl Default for PetHitState {
    fn default() -> Self {
        Self {
            hit_rect: [0.18, 0.14, 0.82, 0.90],
            drag_active: false,
            click_through_enabled: true,
            last_ignored: false,
        }
    }
}

type SharedPetHitState = Arc<Mutex<PetHitState>>;

/// Updates the normalized `[x_min, y_min, x_max, y_max]` interactive hit-test region for the pet.
#[tauri::command]
fn set_pet_hit_rect(
    state: State<'_, SharedPetHitState>,
    x_min: f64,
    y_min: f64,
    x_max: f64,
    y_max: f64,
) {
    if !x_min.is_finite() || !y_min.is_finite() || !x_max.is_finite() || !y_max.is_finite() {
        return;
    }
    let x0 = x_min.clamp(0.0, 1.0);
    let y0 = y_min.clamp(0.0, 1.0);
    let x1 = x_max.clamp(0.0, 1.0);
    let y1 = y_max.clamp(0.0, 1.0);
    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    guard.hit_rect = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
}

/// Marks whether an in-window pointer drag is active so cursor events stay captured.
#[tauri::command]
fn set_pet_drag_active(state: State<'_, SharedPetHitState>, active: bool) {
    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    guard.drag_active = active;
}

/// Enables per-pixel click-through over empty transparent regions of the pet overlay.
#[tauri::command]
fn set_ignore_cursor_events(
    window: Window,
    state: State<'_, SharedPetHitState>,
    ignore: bool,
) -> Result<(), String> {
    window
        .set_ignore_cursor_events(ignore)
        .map_err(|e| e.to_string())?;
    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    guard.last_ignored = ignore;
    Ok(())
}

/// Starts a native OS drag for the frameless transparent companion window.
#[tauri::command]
fn start_window_drag(window: Window) -> Result<(), String> {
    window.start_dragging().map_err(|e| e.to_string())
}

/// Gracefully quits the desktop companion process.
#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

fn main() {
    let hit_state: SharedPetHitState = Arc::new(Mutex::new(PetHitState::default()));

    tauri::Builder::default()
        .manage(hit_state)
        .setup(|app| {
            let toggle_visible =
                MenuItemBuilder::with_id("toggle_visible", "Show / Hide Pet").build(app)?;
            let toggle_top =
                MenuItemBuilder::with_id("toggle_top", "Toggle Always on Top").build(app)?;
            let reset_clickthrough =
                MenuItemBuilder::with_id("reset_clickthrough", "Reset Click-Through").build(app)?;
            let quit = MenuItemBuilder::with_id("quit", "Quit Voxlet Pet").build(app)?;

            let menu = MenuBuilder::new(app)
                .items(&[&toggle_visible, &toggle_top, &reset_clickthrough])
                .separator()
                .item(&quit)
                .build()?;

            let mut tray_builder = TrayIconBuilder::with_id("voxlet-pet-tray")
                .tooltip("Voxlet Desktop Pet")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "toggle_visible" => {
                        if let Some(window) = app.get_webview_window("main") {
                            if window.is_visible().unwrap_or(false) {
                                let _ = window.hide();
                            } else {
                                let _ = window.unminimize();
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        }
                    }
                    "toggle_top" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let next = !window.is_always_on_top().unwrap_or(true);
                            let _ = window.set_always_on_top(next);
                        }
                    }
                    "reset_clickthrough" => {
                        {
                            let state = app.state::<SharedPetHitState>();
                            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                            guard.drag_active = false;
                            guard.click_through_enabled = true;
                            guard.last_ignored = false;
                        }
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.set_ignore_cursor_events(false);
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(window) = tray.app_handle().get_webview_window("main") {
                            let visible = window.is_visible().unwrap_or(false);
                            let focused = window.is_focused().unwrap_or(false);
                            if visible && focused {
                                let _ = window.hide();
                            } else {
                                let _ = window.unminimize();
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            // Poll global OS cursor coordinates at 40 Hz so transparent regions stay click-through
            // without locking out pointer re-entry once the WebView stops receiving DOM mouse events.
            let poll_handle = app.handle().clone();
            let poll_state = app.state::<SharedPetHitState>().inner().clone();
            thread::spawn(move || loop {
                thread::sleep(Duration::from_millis(25));
                let Some(window) = poll_handle.get_webview_window("main") else {
                    break;
                };
                let (Ok(cursor), Ok(pos), Ok(size)) = (
                    window.cursor_position(),
                    window.outer_position(),
                    window.outer_size(),
                ) else {
                    continue;
                };
                let ww = size.width as f64;
                let wh = size.height as f64;
                if ww <= 0.0 || wh <= 0.0 {
                    continue;
                }
                let nx = (cursor.x - pos.x as f64) / ww;
                let ny = (cursor.y - pos.y as f64) / wh;

                let next_ignore = {
                    let mut guard = poll_state.lock().unwrap_or_else(|e| e.into_inner());
                    let [x_min, y_min, x_max, y_max] = guard.hit_rect;
                    let inside_hit_rect =
                        nx >= x_min && nx <= x_max && ny >= y_min && ny <= y_max;
                    let inside_toolbar =
                        (0.05..=0.95).contains(&nx) && (0.84..=1.0).contains(&ny);
                    let inside_interactive =
                        guard.drag_active || inside_hit_rect || inside_toolbar;
                    let should_ignore = guard.click_through_enabled && !inside_interactive;
                    if should_ignore != guard.last_ignored {
                        guard.last_ignored = should_ignore;
                        Some(should_ignore)
                    } else {
                        None
                    }
                };

                if let Some(ignore) = next_ignore {
                    if window.set_ignore_cursor_events(ignore).is_err() {
                        let mut guard = poll_state.lock().unwrap_or_else(|e| e.into_inner());
                        guard.last_ignored = !ignore;
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_pet_hit_rect,
            set_pet_drag_active,
            set_ignore_cursor_events,
            start_window_drag,
            quit_app
        ])
        .run(tauri::generate_context!())
        .expect("failed to launch Voxlet Desktop Pet");
}
