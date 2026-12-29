#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
#[cfg(target_os = "macos")]
mod clients;
mod courier;
mod mcp;
mod roaming;
mod services;
mod storage;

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
    /// Normalized `[x_min, y_min, x_max, y_max]` interactive regions in `[0.0..=1.0]` window coordinates.
    regions: Vec<[f64; 4]>,
    drag_active: bool,
    click_through_enabled: bool,
    last_ignored: bool,
    local_cursor_x: Option<f64>,
}

impl Default for PetHitState {
    fn default() -> Self {
        Self {
            regions: vec![[0.18, 0.14, 0.82, 0.90]],
            drag_active: false,
            click_through_enabled: true,
            last_ignored: false,
            local_cursor_x: None,
        }
    }
}

type SharedPetHitState = Arc<Mutex<PetHitState>>;

/// Click-through temporarily suppresses DOM mouse moves. Expose only the
/// horizontal fraction inside our own overlay while the visitor follows.
#[tauri::command]
fn visitor_cursor(state: State<'_, SharedPetHitState>) -> Option<f64> {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .local_cursor_x
}

/// Only the visible pet, controls and open panels should intercept desktop input.
#[tauri::command]
fn set_pet_hit_regions(state: State<'_, SharedPetHitState>, mut regions: Vec<[f64; 4]>) {
    regions.retain(|r| r.iter().all(|v| v.is_finite()) && r[2] > r[0] && r[3] > r[1]);
    if regions.is_empty() {
        return;
    }
    for coordinate in regions.iter_mut().flatten() {
        *coordinate = coordinate.clamp(0.0, 1.0);
    }
    state.lock().unwrap_or_else(|e| e.into_inner()).regions = regions;
}

/// Marks whether an in-window pointer drag is active so cursor events stay captured.
#[tauri::command]
fn set_pet_drag_active(state: State<'_, SharedPetHitState>, active: bool) {
    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    guard.drag_active = active;
}

/// Updates the native click-through state for the imported player.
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

// Keep the transparent stage centered around the pet when possible. Leave
// space for the dock and sheets even when the user wants a very small pet.
#[tauri::command]
fn resize_companion(window: Window, percent: u16) -> Result<(), String> {
    let Some(monitor) = window.current_monitor().map_err(|e| e.to_string())? else {
        return Ok(());
    };
    let area = monitor.work_area();
    let factor = window.scale_factor().map_err(|e| e.to_string())?;
    let delta = f64::from(percent.clamp(50, 200)) / 100.0 - 1.0;
    let edge = |base: f64, minimum: f64, available: u32| {
        let pixels = ((480.0 + base * delta).max(minimum) * factor).round() as u32;
        pixels.min(available)
    };
    let width = edge(320.0, 344.0, area.size.width);
    let height = edge(248.0, 420.0, area.size.height);
    let old = window.outer_size().map_err(|e| e.to_string())?;
    let pos = window.outer_position().map_err(|e| e.to_string())?;
    let center = |origin: i32, old: u32, new: u32, lower: i32, span: u32| {
        (origin + (old as i32 - new as i32) / 2)
            .clamp(lower, lower + span.saturating_sub(new) as i32)
    };
    let x = center(pos.x, old.width, width, area.position.x, area.size.width);
    let y = center(pos.y, old.height, height, area.position.y, area.size.height);
    window
        .set_size(tauri::PhysicalSize::new(width, height))
        .map_err(|e| e.to_string())?;
    window
        .set_position(tauri::PhysicalPosition::new(x, y))
        .map_err(|e| e.to_string())
}

/// Gracefully quits the desktop companion process.
#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

fn main() {
    let context = tauri::generate_context!();
    #[cfg(target_os = "macos")]
    match std::env::args().nth(1).as_deref() {
        Some("--mcp") => {
            let _ = mcp::stdio(&context.config().identifier);
            return;
        }
        Some("--register-codex") => {
            if let Err(e) = clients::install_codex(&context.config().identifier) {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return;
        }
        _ => (),
    }
    let hit_state: SharedPetHitState = Arc::new(Mutex::new(PetHitState::default()));

    tauri::Builder::default()
        .manage(hit_state)
        .manage(agents::SharedLinks::default())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.manage(clients::Invitations::default());
            let _ = agents::start_agent_service(app.handle().clone(), app.state());
            let toggle_visible =
                MenuItemBuilder::with_id("toggle_visible", "Show / Hide Pet").build(app)?;
            let recall = MenuItemBuilder::with_id("recall", "召回到屏幕中央").build(app)?;
            let toggle_top =
                MenuItemBuilder::with_id("toggle_top", "Toggle Always on Top").build(app)?;
            let reset_clickthrough =
                MenuItemBuilder::with_id("reset_clickthrough", "Reset Click-Through").build(app)?;
            let quit = MenuItemBuilder::with_id("quit", "Quit Voxlet Pet").build(app)?;

            let menu = MenuBuilder::new(app)
                .items(&[&toggle_visible, &recall, &toggle_top, &reset_clickthrough])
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
                    "recall" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.unminimize();
                            let _ = window.show();
                            let _ = window.center();
                            let _ = window.eval("window.dispatchEvent(new Event('voxlet-recall'))");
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
                    guard.local_cursor_x =
                        ((0.0..=1.0).contains(&nx) && (0.0..=1.0).contains(&ny)).then_some(nx);
                    let inside_interactive = guard.drag_active
                        || guard.regions.iter().any(|&[left, top, right, bottom]| {
                            (left..=right).contains(&nx) && (top..=bottom).contains(&ny)
                        });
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
            visitor_cursor,
            roaming::visitor_space,
            roaming::move_visitor,
            resize_companion,
            set_pet_hit_regions,
            set_pet_drag_active,
            set_ignore_cursor_events,
            start_window_drag,
            quit_app,
            storage::load_companion,
            storage::save_companion,
            storage::load_life,
            storage::save_life,
            agents::start_agent_service,
            courier::mount_courier,
            #[cfg(target_os = "macos")]
            clients::desktop_clients,
            #[cfg(target_os = "macos")]
            clients::manage_client,
            #[cfg(target_os = "macos")]
            clients::bind_client,
            agents::take_codex_request,
            agents::connect_agent,
            agents::disconnect_agent,
            agents::answer_agent,
            services::companion_service
        ])
        .run(context)
        .expect("failed to launch Voxlet Desktop Pet");
}
