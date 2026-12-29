#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
#[cfg(target_os = "macos")]
mod clients;
mod courier;
mod hit_regions;
mod mcp;
mod roaming;
mod services;
mod storage;

use std::{sync::Mutex, thread, time::Duration};

use hit_regions::{DragToken, PetHitSample, PetHitState, WindowMetrics};
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, Window, WindowEvent,
};

type SharedPetHitState = Mutex<PetHitState>;

/// Click-through temporarily suppresses DOM mouse moves. Expose only the
/// horizontal fraction inside our own overlay while the visitor follows.
#[tauri::command]
fn visitor_cursor(state: State<'_, SharedPetHitState>) -> Option<f64> {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .cursor()
        .map(|point| point[0])
}

#[tauri::command]
fn begin_pet_hit_session(state: State<'_, SharedPetHitState>) -> u64 {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .begin_player()
}

#[tauri::command]
fn end_pet_hit_session(state: State<'_, SharedPetHitState>, epoch: u64) {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .end_player(epoch);
}

/// Expose normalized coordinates only while inside this window.
#[tauri::command]
fn pet_hit_cursor(state: State<'_, SharedPetHitState>) -> Option<([u64; 2], Option<[f64; 2]>)> {
    let guard = state.lock().unwrap_or_else(|e| e.into_inner());
    Some((guard.player_revision()?, guard.cursor()))
}

/// Only the visible pet, controls and open panels should intercept desktop input.
#[tauri::command]
fn set_pet_hit_regions(state: State<'_, SharedPetHitState>, regions: Vec<[f64; 4]>) {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .set_legacy_hit_regions(regions);
}

/// Applies a versioned hit-region sample normalized to `[0.0..=1.0]` inner window coordinates.
/// Echo the current revision, or null when the session/frame is stale.
#[tauri::command]
fn set_pet_hit_sample(state: State<'_, SharedPetHitState>, sample: PetHitSample) -> Option<u64> {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .apply_hit_sample(sample)
}

/// Marks whether an in-window pointer drag is active so cursor events stay captured.
#[tauri::command]
fn set_pet_drag_active(
    state: State<'_, SharedPetHitState>,
    active: bool,
    token: Option<DragToken>,
) -> bool {
    state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .set_drag_active(active, token)
}

/// Tauri queues changes from other threads. Make the native write and its
/// acknowledgement one main-thread operation, even for legacy callers.
fn on_window_thread<T: Send + 'static>(
    app: &AppHandle,
    update: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let (done, wait) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = done.send(update());
    })
    .map_err(|e| e.to_string())?;
    wait.recv().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_ignore_cursor_events(app: AppHandle, window: Window, ignore: bool) -> Result<(), String> {
    on_window_thread(&app, move || {
        window
            .state::<SharedPetHitState>()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .apply_ignore(ignore, |value| window.set_ignore_cursor_events(value))
            .map_err(|e| e.to_string())
    })?
}

/// Inform the player about invalidation even if the window's logical size did
/// not change. Cursor reads also echo the revision in case an event is missed.
fn update_input(app: &AppHandle, update: impl FnOnce(&mut PetHitState)) {
    let state = app.state::<SharedPetHitState>();
    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    let previous = guard.player_revision();
    update(&mut guard);
    let current = guard.player_revision();
    drop(guard);
    if current == previous {
        return;
    }
    if let (Some([epoch, revision]), Some(window)) = (current, app.get_webview_window("main")) {
        let _ = window.eval(format!(
            "window.dispatchEvent(new CustomEvent('voxlet-hit-reset',{{detail:[{epoch},{revision}]}}))"
        ));
    }
}

fn poll_window(window: &tauri::WebviewWindow) {
    if !window.is_visible().unwrap_or(false) {
        return update_input(window.app_handle(), PetHitState::on_window_hidden);
    }
    let (Ok(cursor), Ok(pos), Ok(size), Ok(scale_factor)) = (
        window.cursor_position(),
        window.inner_position(),
        window.inner_size(),
        window.scale_factor(),
    ) else {
        return;
    };
    #[cfg(target_os = "macos")]
    let Some(cursor_scale) = window
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
    else {
        return;
    };
    #[cfg(not(target_os = "macos"))]
    let cursor_scale = scale_factor;
    let metrics = WindowMetrics {
        inner_x: pos.x,
        inner_y: pos.y,
        inner_width: size.width,
        inner_height: size.height,
        scale_factor,
        cursor_scale,
    };
    update_input(window.app_handle(), |state| {
        if let Some(ignore) = state.poll_cursor(metrics, [cursor.x, cursor.y]) {
            let _ = state.apply_ignore(ignore, |value| window.set_ignore_cursor_events(value));
        }
    });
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
    tauri::Builder::default()
        .manage(SharedPetHitState::default())
        .manage(agents::SharedLinks::default())
        .on_window_event(move |window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::Focused(false) | WindowEvent::CloseRequested { .. } => {
                    update_input(window.app_handle(), PetHitState::invalidate_input);
                }
                WindowEvent::Destroyed => {
                    update_input(window.app_handle(), PetHitState::on_window_destroyed);
                }
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    update_input(window.app_handle(), |state| {
                        state.on_scale_factor_changed(*scale_factor)
                    });
                }
                _ => {}
            }
        })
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
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = on_window_thread(app, move || {
                                update_input(window.app_handle(), |state| {
                                    state.reset_click_through();
                                    let _ = state.apply_ignore(false, |value| {
                                        window.set_ignore_cursor_events(value)
                                    });
                                });
                            });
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
            thread::spawn(move || loop {
                thread::sleep(Duration::from_millis(25));
                let Some(window) = poll_handle.get_webview_window("main") else {
                    break;
                };
                // Keep polling and tray changes in the same event loop. Wait for
                // completion so a blocked desktop cannot accumulate stale polls.
                if on_window_thread(&poll_handle, move || poll_window(&window)).is_err() {
                    break;
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            visitor_cursor,
            begin_pet_hit_session,
            end_pet_hit_session,
            pet_hit_cursor,
            roaming::visitor_space,
            roaming::move_visitor,
            resize_companion,
            set_pet_hit_regions,
            set_pet_hit_sample,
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
