use crate::ditado::acoes::Modo; //
use crate::input;
use crate::notices::Notice;
use crate::settings;
use crate::settings::{OverlayPosition, OverlayStyle};
use serde::{Deserialize, Serialize}; //
use specta::Type; //
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex; //
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Listener, Manager, PhysicalPosition, PhysicalSize};

#[cfg(not(target_os = "macos"))]
use log::debug;

#[cfg(not(target_os = "macos"))]
use tauri::WebviewWindowBuilder;

#[cfg(target_os = "macos")]
use tauri::WebviewUrl;

#[cfg(target_os = "macos")]
use tauri_nspanel::{tauri_panel, CollectionBehavior, PanelBuilder, PanelLevel, StyleMask};

#[cfg(target_os = "linux")]
use crate::utils;

#[cfg(target_os = "linux")]
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

#[cfg(target_os = "macos")]
tauri_panel! {
    panel!(RecordingOverlayPanel {
        config: {
            can_become_key_window: false,
            is_floating_panel: true
        }
    })
}

// Native overlay window sizes (logical points). One window is reused for every
// state and resized in `show_overlay_state`; each size need only be at least as
// large as the card it hosts (the `--ov-*` vars in RecordingOverlay.css). The
// card is CSS-anchored flush to the screen edge, so window height doesn't move
// where the card sits — only OVERLAY_TOP_OFFSET / OVERLAY_BOTTOM_OFFSET do. Keep
// these in sync with the CSS card geometry.
//
// On Windows these sizes are additionally multiplied by the accessibility text
// scale (see windows_text_scale_factor), which WebView2 applies as a zoom.
//
// Compact overlay (Minimal / transcribing / processing): the 40h pill stays
// at 216 wide (--ov-rest-w, --ov-work-w) and only a notice changes its width, so
// the window must fit the widest state plus a little slack. The longest notice
// titles need nearly all of it.
const OVERLAY_WIDTH: f64 = 266.0;
const OVERLAY_HEIGHT: f64 = 50.0;

// Actual is 394x118, just a little extra
const OVERLAY_STREAM_WIDTH: f64 = 400.0;
const OVERLAY_STREAM_HEIGHT: f64 = 120.0;

const NOTICE_STATE: &str = "notice";
const LIVE_NOTICE_STATE: &str = "live_notice";

/// How long a notice holds before the overlay fades it.
const NOTICE_HOLD: Duration = Duration::from_secs(4);

fn is_live_state(state: &str) -> bool {
    state == "streaming" || state == LIVE_NOTICE_STATE
}

/// The notice form that matches the session it replaces, so the window never
/// changes size for one. A notice with no session gets the compact form.
fn notice_state(session_is_live: bool) -> &'static str {
    if session_is_live {
        LIVE_NOTICE_STATE
    } else {
        NOTICE_STATE
    }
}

// tamanho da pílula da Aparência, em milésimos (1000 = normal). Guardado a cada
// show; a janela cresce na mesma escala e a página recebe o mesmo zoom, então o desenho em CSS
// (216 px etc.) não muda.
static ESCALA_PILULA: AtomicU64 = AtomicU64::new(1000);
/// Último zoom dado à página da pílula (milésimos); 1000 = nenhum.
static ZOOM_APLICADO: AtomicU64 = AtomicU64::new(1000);

/// Escala de `aparencia.pilula_tamanho`: "pequena", "normal" ou "grande".
fn escala_pilula(tamanho: &str) -> f64 {
    match tamanho {
        "pequena" => 0.85,
        "grande" => 1.25,
        _ => 1.0,
    }
}

fn escala_atual() -> f64 {
    ESCALA_PILULA.load(Ordering::Relaxed) as f64 / 1000.0
}

/// Overlay window size (logical) for a given UI state.
fn overlay_dimensions(state: &str) -> (f64, f64) {
    let (w, h) = if is_live_state(state) {
        (OVERLAY_STREAM_WIDTH, OVERLAY_STREAM_HEIGHT)
    } else {
        (OVERLAY_WIDTH, OVERLAY_HEIGHT)
    };
    // o menu de modos aberto precisa de altura; a pílula continua colada na borda.
    let extra = if PAINEL_MENU_ABERTO.load(Ordering::Relaxed) {
        PAINEL_MENU_ALTURA
    } else {
        0.0
    };
    let e = escala_atual();
    (w * e, (h + extra) * e)
}

/// Altura extra da janela com o menu de modos aberto (7 itens e folga).
const PAINEL_MENU_ALTURA: f64 = 210.0;
static PAINEL_MENU_ABERTO: AtomicBool = AtomicBool::new(false);

static LAST_MIC_LEVEL_EMIT: AtomicU64 = AtomicU64::new(0);
const EMIT_THROTTLE_MS: u64 = 33; // ~30 FPS

#[cfg(target_os = "macos")]
const OVERLAY_TOP_OFFSET: f64 = 46.0;
#[cfg(any(target_os = "windows", target_os = "linux"))]
const OVERLAY_TOP_OFFSET: f64 = 4.0;

#[cfg(target_os = "macos")]
const OVERLAY_BOTTOM_OFFSET: f64 = 15.0;

#[cfg(any(target_os = "windows", target_os = "linux"))]
const OVERLAY_BOTTOM_OFFSET: f64 = 40.0;

/// Configures the edge and offset of a GTK layer surface. gtk-layer-shell
/// commits anchor and margin changes itself, including while the surface is
/// mapped, so changing position does not require a manual hide/show cycle.
#[cfg(target_os = "linux")]
fn configure_layer_shell_position(gtk_window: &gtk::ApplicationWindow, position: OverlayPosition) {
    let (edge, opposite_edge, margin) = match position {
        OverlayPosition::Top => (Edge::Top, Edge::Bottom, OVERLAY_TOP_OFFSET),
        OverlayPosition::Bottom => (Edge::Bottom, Edge::Top, OVERLAY_BOTTOM_OFFSET),
    };

    gtk_window.set_anchor(edge, true);
    gtk_window.set_anchor(opposite_edge, false);
    gtk_window.set_layer_shell_margin(edge, margin.round() as i32);
    gtk_window.set_layer_shell_margin(opposite_edge, 0);
}

/// Configures a GTK layer surface before it is shown.
///
/// Tauri's normal `set_size` path calls `gtk_window_resize`, but layer surfaces
/// derive their dimensions from GTK's size request. gtk-layer-shell documents
/// the `set_size_request` + `resize(1, 1)` sequence for forcing a new size.
#[cfg(target_os = "linux")]
fn configure_layer_shell_surface(
    gtk_window: &gtk::ApplicationWindow,
    position: OverlayPosition,
    width: f64,
    height: f64,
) {
    use gtk::prelude::{GtkWindowExt, WidgetExt};

    configure_layer_shell_position(gtk_window, position);

    gtk_window.set_size_request(
        width.round().max(1.0) as i32,
        height.round().max(1.0) as i32,
    );
    gtk_window.resize(1, 1);
}

/// Initializes GTK layer shell for Linux overlay window
/// Returns true if layer shell was successfully initialized, false otherwise
#[cfg(target_os = "linux")]
fn init_gtk_layer_shell(overlay_window: &tauri::webview::WebviewWindow) -> bool {
    if utils::env_flag_enabled("HANDY_NO_GTK_LAYER_SHELL") {
        debug!("Skipping GTK layer shell init (HANDY_NO_GTK_LAYER_SHELL is enabled)");
        return false;
    }

    if !gtk_layer_shell::is_supported() {
        return false;
    }

    // Try to get the GTK window from the Tauri webview
    if let Ok(gtk_window) = overlay_window.gtk_window() {
        gtk_window.init_layer_shell();
        gtk_window.set_layer(Layer::Overlay);
        gtk_window.set_keyboard_mode(KeyboardMode::None);
        gtk_window.set_exclusive_zone(0);

        let overlay_position = settings::get_settings(overlay_window.app_handle()).overlay_position;
        configure_layer_shell_surface(&gtk_window, overlay_position, OVERLAY_WIDTH, OVERLAY_HEIGHT);

        let initialized = gtk_window.is_layer_window();
        LAYER_SHELL_ACTIVE.store(initialized, Ordering::SeqCst);
        return initialized;
    }
    false
}

/// Forces a window to be topmost using Win32 API (Windows only)
/// This is more reliable than Tauri's set_always_on_top which can be overridden
#[cfg(target_os = "windows")]
pub(crate) fn force_overlay_topmost(overlay_window: &tauri::webview::WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    };

    // Clone because run_on_main_thread takes 'static
    let overlay_clone = overlay_window.clone();

    // Make sure the Win32 call happens on the UI thread
    let _ = overlay_clone.clone().run_on_main_thread(move || {
        if let Ok(hwnd) = overlay_clone.hwnd() {
            unsafe {
                // Force Z-order: make this window topmost without changing size/pos or stealing focus
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    });
}

fn get_monitor_with_cursor(app_handle: &AppHandle) -> Option<tauri::Monitor> {
    if let Some(mouse_location) = input::get_cursor_position(app_handle) {
        if let Ok(monitors) = app_handle.available_monitors() {
            for monitor in monitors {
                // On Windows both the cursor (enigo -> GetCursorPos) and the
                // monitor bounds are physical pixels, so compare them directly.
                #[cfg(target_os = "windows")]
                if is_mouse_within_monitor(mouse_location, monitor.position(), monitor.size()) {
                    return Some(monitor);
                }

                // macOS/Linux: enigo returns logical coords, so scale the bounds down.
                #[cfg(not(target_os = "windows"))]
                {
                    let scale = monitor.scale_factor();
                    let pos = PhysicalPosition::new(
                        (monitor.position().x as f64 / scale) as i32,
                        (monitor.position().y as f64 / scale) as i32,
                    );
                    let size = PhysicalSize::new(
                        (monitor.size().width as f64 / scale) as u32,
                        (monitor.size().height as f64 / scale) as u32,
                    );
                    if is_mouse_within_monitor(mouse_location, &pos, &size) {
                        return Some(monitor);
                    }
                }
            }
        }
    }

    app_handle.primary_monitor().ok().flatten()
}

fn is_mouse_within_monitor(
    mouse_pos: (i32, i32),
    monitor_pos: &PhysicalPosition<i32>,
    monitor_size: &PhysicalSize<u32>,
) -> bool {
    let (mouse_x, mouse_y) = mouse_pos;
    let PhysicalPosition {
        x: monitor_x,
        y: monitor_y,
    } = *monitor_pos;
    let PhysicalSize {
        width: monitor_width,
        height: monitor_height,
    } = *monitor_size;

    mouse_x >= monitor_x
        && mouse_x < (monitor_x + monitor_width as i32)
        && mouse_y >= monitor_y
        && mouse_y < (monitor_y + monitor_height as i32)
}

/// Returns overlay position in logical coordinates (points on macOS).
///
/// The Bottom anchor uses the macOS work area (visibleFrame) so the overlay
/// tracks the Dock — above it when shown, at the screen edge when hidden.
/// This relies on tauri 2.11's work_area.position.y fix (#14655), the same
/// bug that led PR #969 to abandon work_area for full monitor bounds. Top and
/// the other platforms keep full monitor bounds plus the fixed offsets
/// (work_area is unreliable on Wayland; Windows' offset clears the taskbar).
///
/// We must use LogicalPosition (not PhysicalPosition) because Tauri/tao
/// converts PhysicalPosition using the scale factor of the monitor the window
/// is *currently* on, which is wrong when moving cross-monitor. Windows uses
/// `place_windows_overlay` instead (no single logical space across mixed DPI).
fn calculate_overlay_position(
    app_handle: &AppHandle,
    width: f64,
    height: f64,
) -> Option<(f64, f64)> {
    let monitor = get_monitor_with_cursor(app_handle)?;
    let scale = monitor.scale_factor();
    let monitor_x = monitor.position().x as f64 / scale;
    let monitor_y = monitor.position().y as f64 / scale;
    let monitor_width = monitor.size().width as f64 / scale;

    let settings = settings::get_settings(app_handle);

    let x = monitor_x + (monitor_width - width) / 2.0;
    let y = match settings.overlay_position {
        OverlayPosition::Top => monitor_y + OVERLAY_TOP_OFFSET,
        OverlayPosition::Bottom => {
            // work_area.position shares monitor.position's global coordinate
            // space, so no monitor offset is added.
            #[cfg(target_os = "macos")]
            let bottom = {
                let wa = monitor.work_area();
                (wa.position.y as f64 + wa.size.height as f64) / scale
            };
            #[cfg(not(target_os = "macos"))]
            let bottom = monitor_y + monitor.size().height as f64 / scale;

            bottom - height - OVERLAY_BOTTOM_OFFSET
        }
    };

    Some((x, y))
}

/// Current overlay window size in logical units (points), for repositioning
/// without assuming a fixed size (compact vs. streaming).
#[cfg(not(target_os = "windows"))]
fn current_overlay_logical_size(window: &tauri::webview::WebviewWindow) -> Option<(f64, f64)> {
    let size = window.inner_size().ok()?;
    let scale = window.scale_factor().ok()?;
    Some((size.width as f64 / scale, size.height as f64 / scale))
}

#[cfg(target_os = "windows")]
static WINDOWS_OVERLAY_IS_STREAMING: AtomicBool = AtomicBool::new(false);

/// Windows accessibility text size (Settings > Accessibility > Text size), a
/// separate axis from display scaling that WebView2 applies as a document zoom.
#[cfg(target_os = "windows")]
fn windows_text_scale_factor() -> f64 {
    // Absent until the user moves the slider off 100%; stored as a percentage.
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Accessibility")
        .and_then(|key| key.get_value::<u32, _>("TextScaleFactor"))
        .map(|percent| (percent as f64 / 100.0).clamp(1.0, 2.25))
        .unwrap_or(1.0)
}

/// Overlay rectangle in the destination monitor's physical pixels, so nothing
/// is converted through the window's previous-monitor DPI.
#[cfg(target_os = "windows")]
fn windows_overlay_bounds(
    monitor_position: PhysicalPosition<i32>,
    monitor_size: PhysicalSize<u32>,
    scale: f64,
    text_scale: f64,
    logical_width: f64,
    logical_height: f64,
    overlay_position: OverlayPosition,
) -> (i32, i32, i32, i32) {
    // Grow the window with the text scale; offsets stay DPI-only since the
    // card sits flush against the window's screen-edge side.
    let content_scale = scale * text_scale;
    let width = (logical_width * content_scale).round().max(1.0) as i32;
    let height = (logical_height * content_scale).round().max(1.0) as i32;
    let x = (monitor_position.x as f64 + (monitor_size.width as f64 - width as f64) / 2.0).round()
        as i32;
    let y = match overlay_position {
        OverlayPosition::Top => {
            (monitor_position.y as f64 + OVERLAY_TOP_OFFSET * scale).round() as i32
        }
        OverlayPosition::Bottom => (monitor_position.y as f64 + monitor_size.height as f64
            - height as f64
            - OVERLAY_BOTTOM_OFFSET * scale)
            .round() as i32,
    };

    (x, y, width, height)
}

/// Moves and sizes the overlay in one native SetWindowPos, bypassing tao's
/// current-DPI logical conversion that mislands cross-monitor moves.
#[cfg(target_os = "windows")]
fn place_windows_overlay(
    app_handle: &AppHandle,
    overlay_window: &tauri::webview::WebviewWindow,
    logical_width: f64,
    logical_height: f64,
) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};

    let monitor = get_monitor_with_cursor(app_handle)
        .ok_or_else(|| "failed to determine the monitor containing the cursor".to_string())?;
    let text_scale = windows_text_scale_factor();
    let (x, y, width, height) = windows_overlay_bounds(
        *monitor.position(),
        *monitor.size(),
        monitor.scale_factor(),
        text_scale,
        logical_width,
        logical_height,
        settings::get_settings(app_handle).overlay_position,
    );
    let hwnd = overlay_window
        .hwnd()
        .map_err(|error| format!("failed to get overlay window handle: {error}"))?;

    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
        .map_err(|error| format!("failed to set overlay bounds: {error}"))?;
    }

    log::debug!(
        "windows overlay bounds: x={} y={} width={} height={} scale={} text_scale={}",
        x,
        y,
        width,
        height,
        monitor.scale_factor(),
        text_scale
    );
    Ok(())
}

/// Creates the recording overlay window and keeps it hidden by default
#[cfg(not(target_os = "macos"))]
pub fn create_recording_overlay(app_handle: &AppHandle) {
    registrar_painel(app_handle); //
                                  // On Linux (Wayland), monitor detection often fails, but we don't need exact coordinates
                                  // for Layer Shell as we use anchors. On other platforms, we require a monitor.
    #[cfg(not(target_os = "linux"))]
    {
        let position = calculate_overlay_position(app_handle, OVERLAY_WIDTH, OVERLAY_HEIGHT);
        if position.is_none() {
            debug!("Failed to determine overlay position, not creating overlay window");
            return;
        }
    }

    // On X11 the overlay must stay resizable. tao turns resizing off on the
    // first map, and GTK then sizes a non-resizable window to its content's
    // natural size, which WebKitWebView reports as 200px tall. The window
    // grew past the 50px its position was computed for, and the card, anchored
    // to the window's bottom edge, was drawn below the screen (#1950). The
    // window has no decorations, so this offers the user nothing new.
    #[cfg(target_os = "linux")]
    let resizable = !utils::is_wayland();
    #[cfg(not(target_os = "linux"))]
    let resizable = false;

    // Position starts unset — update_overlay_position() sets the correct
    // LogicalPosition before the overlay is shown.
    let mut builder = WebviewWindowBuilder::new(
        app_handle,
        "recording_overlay",
        tauri::WebviewUrl::App("src/overlay/index.html".into()),
    )
    .title("Recording")
    .resizable(resizable)
    .inner_size(OVERLAY_WIDTH, OVERLAY_HEIGHT)
    .shadow(false)
    .maximizable(false)
    .minimizable(false)
    .closable(false)
    .accept_first_mouse(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .transparent(true)
    .focusable(false)
    .focused(false)
    .visible(false);

    if let Some(data_dir) = crate::portable::data_dir() {
        builder = builder.data_directory(data_dir.join("webview"));
    }

    #[allow(unused_variables)]
    match builder.build() {
        Ok(window) => {
            #[cfg(target_os = "linux")]
            {
                // Try to initialize GTK layer shell, ignore errors if compositor doesn't support it
                if init_gtk_layer_shell(&window) {
                    debug!("GTK layer shell initialized for overlay window");
                } else {
                    debug!("GTK layer shell not available, falling back to regular window");
                    // X11 fallback: otherwise the WM activates the overlay on map and steals focus (#2316)
                    if let Ok(gtk_window) = window.gtk_window() {
                        use gtk::prelude::GtkWindowExt;
                        gtk_window.set_focus_on_map(false);
                    }
                }
            }

            debug!("Recording overlay window created successfully (hidden)");
        }
        Err(e) => {
            debug!("Failed to create recording overlay window: {}", e);
        }
    }
}

/// Creates the recording overlay panel and keeps it hidden by default (macOS)
#[cfg(target_os = "macos")]
pub fn create_recording_overlay(app_handle: &AppHandle) {
    registrar_painel(app_handle); //
    if let Some((x, y)) = calculate_overlay_position(app_handle, OVERLAY_WIDTH, OVERLAY_HEIGHT) {
        // PanelBuilder creates a Tauri window then converts it to NSPanel.
        // The window remains registered, so get_webview_window() still works.
        match PanelBuilder::<_, RecordingOverlayPanel>::new(app_handle, "recording_overlay")
            .url(WebviewUrl::App("src/overlay/index.html".into()))
            .title("Recording")
            .position(tauri::Position::Logical(tauri::LogicalPosition { x, y }))
            .level(PanelLevel::Status)
            .size(tauri::Size::Logical(tauri::LogicalSize {
                width: OVERLAY_WIDTH,
                height: OVERLAY_HEIGHT,
            }))
            .has_shadow(false)
            .transparent(true)
            .no_activate(true)
            .corner_radius(0.0)
            .style_mask(StyleMask::empty().borderless().nonactivating_panel())
            .with_window(|w| w.decorations(false).transparent(true).focusable(false))
            .collection_behavior(
                CollectionBehavior::new()
                    .can_join_all_spaces()
                    .full_screen_auxiliary(),
            )
            .build()
        {
            Ok(panel) => {
                panel.hide();
            }
            Err(e) => {
                log::error!("Failed to create recording overlay panel: {}", e);
            }
        }
    }
}

fn show_overlay_state(app_handle: &AppHandle, state: &str) {
    // outro estado tomou a pílula: ela já não mostra o texto esperando.
    if state != "pendente" {
        PENDENTE_VISIVEL.store(false, Ordering::SeqCst);
    }
    // Whether the overlay shows at all is governed by overlay_style; position
    // only chooses Top vs Bottom placement. Checked here (off the main thread)
    // so the common overlay-disabled case never pays for a main-thread hop.
    let settings = settings::get_settings(app_handle);
    if settings.overlay_style == OverlayStyle::None {
        return;
    }
    let escala = escala_pilula(&settings.aparencia.pilula_tamanho);
    ESCALA_PILULA.store((escala * 1000.0).round() as u64, Ordering::Relaxed);
    OVERLAY_SESSION_SHOWING.store(true, Ordering::SeqCst);
    OVERLAY_SESSION_LIVE.store(is_live_state(state), Ordering::SeqCst);

    // The rest queries monitors and the cursor and mutates window geometry. On
    // Linux the monitor/cursor lookups hit GDK/Xlib on the process's shared X11
    // connection, which is only safe from the GTK main thread — running them on
    // a background thread corrupts the connection and hard-crashes the app
    // (issue #227). Hop to the main thread on every platform to keep the
    // geometry path uniform (a no-op cost on Windows, and it also keeps macOS's
    // NSScreen access main-thread-correct). run_on_main_thread runs the closure
    // inline when already on the main thread, so this never deadlocks.
    let handle = app_handle.clone();
    let state = state.to_string();
    let _ = app_handle.run_on_main_thread(move || show_overlay_state_on_main(&handle, &state));
}

fn show_overlay_state_on_main(app_handle: &AppHandle, state: &str) {
    // Size the overlay for this state (compact vs. streaming), then position it.
    let (width, height) = overlay_dimensions(state);
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        // Invalidate any delayed hide still in flight from a previous session
        // (see `hide_recording_overlay`).
        OVERLAY_SHOW_GENERATION.fetch_add(1, Ordering::SeqCst);
        // o conteúdo acompanha a escala da janela (tamanho da pílula). Só quando muda:
        // no "normal" de sempre a página nunca recebe zoom, como antes (o WebView2 já aplica o
        // tamanho de texto do Windows por conta própria).
        let escala = ESCALA_PILULA.load(Ordering::Relaxed);
        if ZOOM_APLICADO.swap(escala, Ordering::Relaxed) != escala {
            let _ = overlay_window.set_zoom(escala_atual());
        }

        #[cfg(target_os = "linux")]
        let shown_with_layer_shell = if LAYER_SHELL_ACTIVE.load(Ordering::SeqCst) {
            let position = settings::get_settings(app_handle).overlay_position;
            match overlay_window.gtk_window() {
                Ok(gtk_window) => {
                    configure_layer_shell_surface(&gtk_window, position, width, height)
                }
                Err(error) => log::error!("Failed to access GTK overlay window: {error}"),
            }
            let _ = overlay_window.show();
            true
        } else {
            false
        };
        #[cfg(not(target_os = "linux"))]
        let shown_with_layer_shell = false;

        if !shown_with_layer_shell {
            let size_started = std::time::Instant::now();
            #[cfg(not(target_os = "windows"))]
            let _ =
                overlay_window.set_size(tauri::Size::Logical(tauri::LogicalSize { width, height }));
            #[cfg(target_os = "windows")]
            WINDOWS_OVERLAY_IS_STREAMING.store(is_live_state(state), Ordering::Relaxed);
            let size_elapsed = size_started.elapsed();

            let pos_started = std::time::Instant::now();
            #[cfg(not(target_os = "windows"))]
            let set_pos_elapsed =
                if let Some((x, y)) = calculate_overlay_position(app_handle, width, height) {
                    let set_pos_started = std::time::Instant::now();
                    let _ = overlay_window
                        .set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
                    set_pos_started.elapsed()
                } else {
                    std::time::Duration::ZERO
                };
            #[cfg(target_os = "windows")]
            let set_pos_elapsed = {
                let set_pos_started = std::time::Instant::now();
                if let Err(error) =
                    place_windows_overlay(app_handle, &overlay_window, width, height)
                {
                    log::error!("Failed to place recording overlay: {error}");
                }
                set_pos_started.elapsed()
            };
            let pos_calc_elapsed = pos_started.elapsed() - set_pos_elapsed;

            let show_started = std::time::Instant::now();
            let _ = overlay_window.show();
            let show_elapsed = show_started.elapsed();

            // On Windows, aggressively re-assert "topmost" in the native Z-order after showing
            #[cfg(target_os = "windows")]
            force_overlay_topmost(&overlay_window);

            // Re-assert bounds after show(): the pre-show move crosses the DPI
            // boundary, and tao's WM_DPICHANGED reflow clobbers the first placement.
            #[cfg(target_os = "windows")]
            if let Err(error) = place_windows_overlay(app_handle, &overlay_window, width, height) {
                log::error!("Failed to re-assert recording overlay position: {error}");
            }

            log::debug!(
                "overlay '{}': set_size={:?} pos_calc={:?} set_pos={:?} show={:?}",
                state,
                size_elapsed,
                pos_calc_elapsed,
                set_pos_elapsed,
                show_elapsed
            );
        }

        let _ = overlay_window.emit("show-overlay", state);
    }
}

// painel único do Ctrl + Espaço: modo escolhido, seleção copiada ao abrir e
// o mini-player de leitura dentro da pílula. Os modos em si são os de ditado/acoes.rs.

/// Configuração do painel, guardada em `AppSettings`. A animação e o tamanho da pílula ficam na
/// Aparência (`AparenciaConfig`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type, Default)]
#[serde(default)]
pub struct PainelConfig {
    /// Lê a seleção pela UI Automation ao abrir o painel (sem tecla), para "Ler isto" já estar
    /// pronto. Desligado por padrão: apps Chromium/Electron ligam a árvore de acessibilidade
    /// inteira quando consultados assim, o que custaria memória e CPU a cada Ctrl + Espaço. Sem
    /// isso, a seleção só é lida quando o usuário escolhe Ler ou Comando.
    pub ler_selecao_ao_abrir: bool,
}

/// Animações aceitas em `aparencia.animacao_pilula` (espelha `src/components/overlay/animacoes.ts`).
pub const ANIMACOES_PILULA: [&str; 8] = [
    "barras",
    "circulo",
    "onda",
    "pontinhos",
    "orbe",
    "concentricas",
    "espelhado",
    "logo",
];

/// Modo escolhido no painel: 0 ditado, 1 prompt, 4 ler (com a revisão), 5 Lia.
static PAINEL_MODO: AtomicU8 = AtomicU8::new(0);
/// Seleção lida ao abrir o painel (ou ao escolher Ler); vazia quando não há.
static SELECAO_PAINEL: Mutex<String> = Mutex::new(String::new());
/// Muda a cada painel aberto: uma leitura atrasada de um painel anterior não vale no atual.
static SELECAO_GERACAO: AtomicU64 = AtomicU64::new(0);
/// A gravação na tela é a do Ctrl + Espaço: as setas trocam o modo.
static PAINEL_ATIVO: AtomicBool = AtomicBool::new(false);
/// O mini-player está na tela (a pílula foi mostrada pela leitura, não pela gravação).
static PLAYER_VISIVEL: AtomicBool = AtomicBool::new(false);
// ouvir antes de colar: a pílula mostra "Colar" e "Descartar" enquanto há texto esperando.
static PENDENTE_VISIVEL: AtomicBool = AtomicBool::new(false);
/// Muda a cada evento do leitor, para cancelar um mostrar-player ainda em espera.
static PLAYER_GERACAO: AtomicU64 = AtomicU64::new(0);

const PAINEL_DITADO: u8 = 0;
const PAINEL_PROMPT: u8 = 1;
const PAINEL_LER: u8 = 4;
// a Lia (a antiga Conversa) só aparece no painel quando está ligada (ver `ordem_modos`).
const PAINEL_CONVERSA: u8 = 5;

/// Código do modo pelo nome usado no painel e nas falas. Os modos que acabaram seguem valendo
/// como nome falado, levando ao equivalente: Comando à Lia, Nota ao Ditado, Revisão ao Ler.
fn codigo_do_nome(nome: &str) -> Option<u8> {
    match nome {
        "ditado" | "nota" => Some(PAINEL_DITADO),
        "prompt" => Some(PAINEL_PROMPT),
        "conversa" | "lia" | "comando" => Some(PAINEL_CONVERSA),
        "ler" | "revisao" => Some(PAINEL_LER),
        _ => None,
    }
}

fn nome_do_codigo(codigo: u8) -> &'static str {
    match codigo {
        PAINEL_PROMPT => "prompt",
        PAINEL_CONVERSA => "conversa",
        PAINEL_LER => "ler",
        _ => "ditado",
    }
}

/// Modo do ditado para um código. No Ler, uma fala que não é pedido de revisão vira ditado (ver `finalizar`).
fn modo_de_codigo(codigo: u8) -> Modo {
    match codigo {
        PAINEL_PROMPT => Modo::Prompt,
        PAINEL_CONVERSA => Modo::Conversa,
        PAINEL_LER => Modo::Ler,
        _ => Modo::Normal,
    }
}

fn codigo_de_modo(modo: Modo) -> u8 {
    match modo {
        Modo::Prompt => PAINEL_PROMPT,
        Modo::Conversa => PAINEL_CONVERSA,
        Modo::Ler => PAINEL_LER,
        Modo::Normal => PAINEL_DITADO,
    }
}

/// Seleção lida ao abrir o painel (vazia quando não há). Quem a usa não precisa de tecla.
pub fn selecao_do_painel() -> String {
    selecao_painel().clone()
}

fn selecao_painel() -> std::sync::MutexGuard<'static, String> {
    SELECAO_PAINEL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Guarda a seleção lida, se ainda for do painel que a pediu.
fn guardar_selecao_painel(app: &AppHandle, geracao: u64, texto: String) {
    if SELECAO_GERACAO.load(Ordering::SeqCst) != geracao {
        return;
    }
    *selecao_painel() = texto.clone();
    let _ = app.emit("painel-selecao", texto);
}

/// Chamado quando uma gravação começa. Mostra o modo no painel e, no Ctrl + Espaço, lê a seleção
/// pela UI Automation em segundo plano, para "Ler isto". Abrir o painel nunca aperta tecla.
pub fn painel_iniciar(app: &AppHandle, binding_id: &str, modo: Modo) {
    crate::conversa::interromper(app); // a fala da Conversa cala ao começar a gravar
    PLAYER_VISIVEL.store(false, Ordering::SeqCst);
    let painel = binding_id == "transcribe";
    PAINEL_ATIVO.store(painel, Ordering::SeqCst);
    // A pílula só mostra o botão de modo no Ctrl + Espaço.
    let _ = app.emit("painel-ativo", painel);
    PAINEL_MENU_ABERTO.store(false, Ordering::Relaxed);
    if painel {
        let nomes: Vec<&str> = ordem_modos(app).into_iter().map(nome_do_codigo).collect();
        let _ = app.emit("painel-modos", nomes);
    }
    // a pergunta feita por cima da resposta abre no modo Conversa.
    let por_voz = crate::conversa::tomar_pedido_por_voz();
    // com uma revisão aberta, o painel volta nela (no Ler, não no ditado).
    let inicial = if painel && por_voz {
        PAINEL_CONVERSA
    } else if painel && crate::voz::revisao::aberta() {
        PAINEL_LER
    } else {
        PAINEL_DITADO
    };
    if painel {
        PAINEL_MODO.store(inicial, Ordering::SeqCst);
    }
    let codigo = if painel {
        inicial
    } else {
        codigo_de_modo(modo)
    };
    let _ = app.emit("painel-modo", nome_do_codigo(codigo));
    if codigo == PAINEL_CONVERSA {
        crate::conversa::aquecer(app); //
    }
    let geracao = SELECAO_GERACAO.fetch_add(1, Ordering::SeqCst) + 1;
    selecao_painel().clear();
    let _ = app.emit("painel-selecao", "");
    if !painel || !settings::get_settings(app).painel.ler_selecao_ao_abrir {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let crate::selecao::Uia::Texto(t) = crate::selecao::ler_uia(crate::selecao::PRAZO_FUNDO)
        {
            if !t.trim().is_empty() {
                guardar_selecao_painel(&app, geracao, t);
            }
        }
    });
}

/// A gravação que começou por último é a do Ctrl + Espaço (as setas são registradas com o Esc).
pub fn painel_do_atalho() -> bool {
    PAINEL_ATIVO.load(Ordering::SeqCst)
}

/// O painel está na Lia ou no Ler (a revisão), que não são ditado (nem áudio nem histórico).
pub fn painel_fora_do_historico() -> bool {
    painel_do_atalho()
        && matches!(
            PAINEL_MODO.load(Ordering::SeqCst),
            PAINEL_CONVERSA | PAINEL_LER
        )
}

/// As setas trocam o modo do painel? Só com a gravação do Ctrl + Espaço na tela.
fn painel_ativo() -> bool {
    painel_do_atalho() && is_session_showing()
}

/// Ordem dos modos nas setas e no botão da pílula: Ditado, Prompt, Ler, Lia. A Lia entra só quando está ligada.
fn ordem_modos(app: &AppHandle) -> Vec<u8> {
    let mut ordem = vec![PAINEL_DITADO, PAINEL_PROMPT, PAINEL_LER];
    if crate::conversa::ativo(app) {
        ordem.push(PAINEL_CONVERSA); //
    }
    ordem
}

/// Próximo modo (ou anterior, com `passo` negativo).
fn vizinho(app: &AppHandle, codigo: u8, passo: i32) -> u8 {
    let ordem = ordem_modos(app);
    let n = ordem.len() as i32;
    let i = ordem.iter().position(|&c| c == codigo).unwrap_or(0) as i32;
    ordem[(i + passo).rem_euclid(n) as usize]
}

/// O painel (Ctrl + Espaço) está no modo Conversa.
pub fn painel_em_conversa() -> bool {
    painel_ativo() && PAINEL_MODO.load(Ordering::SeqCst) == PAINEL_CONVERSA
}

/// Seta esquerda (-1) ou direita (+1) durante a gravação do Ctrl + Espaço.
pub fn painel_passo(app: &AppHandle, passo: i32) {
    if !painel_ativo() {
        return;
    }
    let novo = vizinho(app, PAINEL_MODO.load(Ordering::SeqCst), passo);
    definir_modo(app, novo, Some(passo));
}

/// Troca o modo do painel. Ler sem seleção lida ao abrir lê agora, e só aí pode copiar (o usuário
/// pediu). Entrar na Lia ou sair dela com uma gravação aberta a descarta em silêncio e recomeça
/// vazia no modo escolhido: a fala de um modo nunca vai para o outro.
fn definir_modo(app: &AppHandle, codigo: u8, passo: Option<i32>) {
    trocar_modo(app, codigo, passo, false);
}

/// `recomecou`: a gravação acabou de ser aberta por esta própria troca (não descarta de novo).
fn trocar_modo(app: &AppHandle, codigo: u8, passo: Option<i32>, recomecou: bool) {
    // Trocar de modo só faz sentido com uma gravação na tela.
    if !is_session_showing() {
        return;
    }
    // a Lia desligada não existe no painel.
    if codigo == PAINEL_CONVERSA && !crate::conversa::ativo(app) {
        return;
    }
    // entrar na Lia ou sair dela com a gravação aberta: a sessão contínua acaba, o
    // microfone do "interromper falando" fecha e o áudio gravado até aqui é descartado. A gravação
    // nova começa vazia no modo escolhido e nunca herda o silêncio curto nem o áudio do outro modo.
    let gravando = app
        .state::<std::sync::Arc<crate::managers::audio::AudioRecordingManager>>()
        .is_recording();
    let em_conversa = PAINEL_MODO.load(Ordering::SeqCst) == PAINEL_CONVERSA;
    if !recomecou
        && crate::conversa::troca_descarta_audio(em_conversa, codigo == PAINEL_CONVERSA, gravando)
    {
        crate::conversa::sair_da_conversa(app);
        crate::voz::revisao::encerrar();
        PAINEL_MODO.store(PAINEL_DITADO, Ordering::SeqCst);
        crate::utils::descartar_operacao(app);
        let app = app.clone();
        std::thread::spawn(move || {
            if let Some(c) = app.try_state::<crate::TranscriptionCoordinator>() {
                c.send_external_input("transcribe", "painel");
            }
            // A pílula nova abre no Ditado; depois entra o modo escolhido.
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(50));
                if is_session_showing() && painel_ativo() {
                    if codigo != PAINEL_DITADO {
                        trocar_modo(&app, codigo, passo, true);
                    }
                    return;
                }
            }
        });
        return;
    }
    // Sair do Ler encerra a revisão aberta.
    if codigo != PAINEL_LER {
        crate::voz::revisao::encerrar();
    }
    match codigo {
        PAINEL_LER => {
            PAINEL_MODO.store(PAINEL_LER, Ordering::SeqCst);
            let _ = app.emit("painel-modo", nome_do_codigo(PAINEL_LER));
            if !selecao_painel().trim().is_empty() {
                return;
            }
            let geracao = SELECAO_GERACAO.load(Ordering::SeqCst);
            let app = app.clone();
            std::thread::spawn(move || {
                if let Ok(Some(t)) = crate::selecao::ler_com_copia(&app) {
                    guardar_selecao_painel(&app, geracao, t);
                }
            });
        }
        _ => {
            PAINEL_MODO.store(codigo, Ordering::SeqCst);
            let _ = app.emit("painel-modo", nome_do_codigo(codigo));
            if codigo == PAINEL_CONVERSA {
                crate::conversa::aquecer(app); //
            }
        }
    }
}

/// "Ler isto": descarta a gravação (sem item "cancelado" no histórico) e lê a seleção do painel.
#[tauri::command]
#[specta::specta]
pub fn painel_ler_selecao(app: AppHandle) {
    let texto = selecao_painel().clone();
    crate::utils::descartar_operacao(&app);
    if !texto.trim().is_empty() {
        crate::voz::falar(&app, texto);
    }
}

/// Modo da gravação que acaba de parar: o do painel no Ctrl + Espaço, o do atalho nos outros.
pub fn modo_para_parada(modo: Modo, binding_id: &str) -> Modo {
    if binding_id == "transcribe" {
        modo_de_codigo(PAINEL_MODO.load(Ordering::SeqCst))
    } else {
        modo
    }
}

/// Minúsculas, sem acento e sem pontuação: "Prompt," vira "prompt".
fn palavra_normal(palavra: &str) -> String {
    palavra
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            outro => outro,
        })
        .collect()
}

/// Primeira palavra e o resto do texto (a partir do espaço seguinte). Corta só em espaço,
/// então nunca quebra um caractere UTF-8.
fn proxima_palavra(texto: &str) -> Option<(&str, &str)> {
    let t = texto.trim_start();
    if t.is_empty() {
        return None;
    }
    let fim = t.find(char::is_whitespace).unwrap_or(t.len());
    Some((&t[..fim], &t[fim..]))
}

/// Fala "modo prompt, escreva um e-mail" (em inglês, "prompt mode, write an email"): devolve o
/// código do modo e o resto do texto. Só vale o idioma da fala. Comando leva à Lia, Nota ao
/// Ditado e Revisão ao Ler (ver `codigo_do_nome`).
pub fn modo_falado(texto: &str, lingua: lalia_core::Lingua) -> Option<(u8, &str)> {
    let (primeira, resto) = proxima_palavra(texto)?;
    let (nome, resto) = match lingua {
        lalia_core::Lingua::Pt => {
            if palavra_normal(primeira) != "modo" {
                return None;
            }
            let (segunda, resto) = proxima_palavra(resto)?;
            (codigo_do_nome(&palavra_normal(segunda))?, resto)
        }
        lalia_core::Lingua::En => {
            let (segunda, resto) = proxima_palavra(resto)?;
            if palavra_normal(segunda) != "mode" {
                return None;
            }
            let codigo = match palavra_normal(primeira).as_str() {
                "dictation" | "note" => PAINEL_DITADO,
                "prompt" => PAINEL_PROMPT,
                "lia" | "lalia" | "command" => PAINEL_CONVERSA,
                "read" | "reading" | "review" => PAINEL_LER,
                _ => return None,
            };
            (codigo, resto)
        }
    };
    let codigo = nome;
    let resto = resto.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, ',' | '.' | ':' | ';' | '-' | '—' | '–')
    });
    Some((codigo, resto))
}

/// No fim da gravação: "modo prompt, ..." troca o modo desta vez e tira a frase de modo do texto.
/// A Lia só entra se estiver ligada, e o Ler só com um pedido de revisão para o texto selecionado;
/// senão a frase segue como ditado.
pub fn modo_pela_fala(app: &AppHandle, modo: Modo, texto: &str) -> (Modo, String) {
    match modo_falado(
        texto,
        crate::tray_i18n::lingua(&crate::settings::get_settings(app)),
    ) {
        Some((codigo, resto))
            if match codigo {
                PAINEL_CONVERSA => crate::conversa::ativo(app),
                PAINEL_LER => crate::voz::revisao::vale_no_ler(app, resto),
                _ => true,
            } =>
        {
            (modo_de_codigo(codigo), resto.to_string())
        }
        _ => (modo, texto.to_string()),
    }
}

/// Texto de um evento que o frontend emitiu com `emit("nome", "texto")`.
fn payload_texto(payload: &str) -> Option<String> {
    serde_json::from_str::<String>(payload).ok()
}

/// O leitor está lendo ou pausado (qualquer coisa além de "parado")?
fn leitor_ocupado(payload: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(payload)
        .ok()
        .and_then(|v| v.get("estado")?.as_str().map(|e| e != "parado"))
        .unwrap_or(false)
}

/// Liga os eventos do painel. Chamado uma vez, ao criar a janela da pílula.
pub fn registrar_painel(app: &AppHandle) {
    let app_modo = app.clone();
    app.listen("painel-definir-modo", move |evento| {
        let Some(nome) = payload_texto(evento.payload()) else {
            return;
        };
        // Só a gravação do Ctrl + Espaço troca de modo; nos outros atalhos o modo é o do atalho.
        if !painel_ativo() {
            return;
        }
        // "proximo" é o botão de modo da pílula: o mesmo que a seta direita.
        if nome == "proximo" {
            let novo = vizinho(&app_modo, PAINEL_MODO.load(Ordering::SeqCst), 1);
            definir_modo(&app_modo, novo, Some(1));
            return;
        }
        if let Some(codigo) = codigo_do_nome(&nome) {
            definir_modo(&app_modo, codigo, None);
        }
    });

    // O menu de modos abre e fecha: a janela cresce para caber nele.
    let app_menu = app.clone();
    app.listen("painel-menu", move |evento| {
        let aberto = evento.payload().trim() == "true";
        if PAINEL_MENU_ABERTO.swap(aberto, Ordering::Relaxed) != aberto {
            redimensionar_janela(&app_menu);
        }
    });

    // Mini-player: enquanto o leitor fala, a pílula mostra o player. Quando para, some.
    let app_leitor = app.clone();
    app.listen("voz-leitor", move |evento| {
        let geracao = PLAYER_GERACAO.fetch_add(1, Ordering::SeqCst) + 1;
        if !leitor_ocupado(evento.payload()) {
            // Com um texto esperando ("ouvir antes de colar"), a pílula fica.
            // Na sessão contínua a pílula fica: a próxima escuta toma o lugar do player.
            if PLAYER_VISIVEL.swap(false, Ordering::SeqCst)
                && !PENDENTE_VISIVEL.load(Ordering::SeqCst)
                && !crate::conversa::sessao_ativa()
            {
                hide_recording_overlay(&app_leitor);
            }
            return;
        }
        if PLAYER_VISIVEL.load(Ordering::SeqCst) {
            return;
        }
        // Espera um pouco: "Ler isto" cancela a gravação (que esconde a pílula) logo antes.
        let app = app_leitor.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            if PLAYER_GERACAO.load(Ordering::SeqCst) != geracao
                || (is_session_showing() && !crate::conversa::sessao_ativa())
                || PLAYER_VISIVEL.load(Ordering::SeqCst)
                || PENDENTE_VISIVEL.load(Ordering::SeqCst)
            {
                return;
            }
            PLAYER_VISIVEL.store(true, Ordering::SeqCst);
            show_overlay_state(&app, "player");
        });
    });
}

/// Mostra a pílula com "Colar" e "Descartar" (ouvir antes de colar).
pub fn mostrar_pendente(app: &AppHandle) {
    PENDENTE_VISIVEL.store(true, Ordering::SeqCst);
    show_overlay_state(app, "pendente");
}

/// Some com a pílula do texto esperando (colado, descartado ou vencido), se ela ainda estiver na
/// tela: uma gravação que tomou a pílula depois cuida dela sozinha.
pub fn esconder_pendente(app: &AppHandle) {
    if PENDENTE_VISIVEL.swap(false, Ordering::SeqCst) {
        hide_recording_overlay(app);
    }
}

/// Guarda as opções do painel.
#[tauri::command]
#[specta::specta]
pub fn painel_salvar_config(app: AppHandle, config: PainelConfig) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.painel = config;
    settings::write_settings(&app, settings);
    Ok(())
}

#[cfg(test)]
mod testes_painel {
    use super::*;

    #[test]
    fn reconhece_modo_no_comeco_da_fala() {
        assert_eq!(
            modo_falado("Modo prompt, escreva um e-mail", lalia_core::Lingua::Pt),
            Some((PAINEL_PROMPT, "escreva um e-mail"))
        );
        // Os modos que acabaram levam ao equivalente.
        assert_eq!(
            modo_falado("modo Comando.", lalia_core::Lingua::Pt),
            Some((PAINEL_CONVERSA, ""))
        );
        assert_eq!(
            modo_falado("MODO nota", lalia_core::Lingua::Pt),
            Some((PAINEL_DITADO, ""))
        );
        assert_eq!(
            modo_falado("modo revisão, troca casa por carro", lalia_core::Lingua::Pt),
            Some((PAINEL_LER, "troca casa por carro"))
        );
        assert_eq!(
            modo_falado("modo Lia, que horas são", lalia_core::Lingua::Pt),
            Some((PAINEL_CONVERSA, "que horas são"))
        );
        assert_eq!(
            modo_falado("modo ditado isto", lalia_core::Lingua::Pt),
            Some((PAINEL_DITADO, "isto"))
        );
    }

    #[test]
    fn modo_falado_em_ingles_so_vale_em_ingles() {
        use lalia_core::Lingua::{En, Pt};
        assert_eq!(
            modo_falado("Prompt mode, write an email", En),
            Some((PAINEL_PROMPT, "write an email"))
        );
        assert_eq!(
            modo_falado("dictation mode.", En),
            Some((PAINEL_DITADO, ""))
        );
        assert_eq!(modo_falado("read mode", En), Some((PAINEL_LER, "")));
        assert_eq!(
            modo_falado("Lia mode, what time is it", En),
            Some((PAINEL_CONVERSA, "what time is it"))
        );
        // palavra comum e idioma trocado não trocam o modo
        assert_eq!(modo_falado("the prompt mode is good", En), None);
        assert_eq!(modo_falado("read the mode", En), None);
        assert_eq!(modo_falado("modo prompt, oi", En), None);
        assert_eq!(modo_falado("prompt mode, hi", Pt), None);
    }

    #[test]
    fn nao_troca_quando_nao_e_pedido_de_modo() {
        assert_eq!(
            modo_falado("o modo prompt é bom", lalia_core::Lingua::Pt),
            None
        );
        assert_eq!(modo_falado("módulo prompt", lalia_core::Lingua::Pt), None);
        assert_eq!(modo_falado("modo", lalia_core::Lingua::Pt), None);
        assert_eq!(modo_falado("modo inventado", lalia_core::Lingua::Pt), None);
        assert_eq!(modo_falado("", lalia_core::Lingua::Pt), None);
    }

    #[test]
    fn nao_quebra_texto_com_acento_nem_caractere_longo() {
        assert_eq!(
            modo_falado("modo nota ação é bom", lalia_core::Lingua::Pt),
            Some((PAINEL_DITADO, "ação é bom"))
        );
        assert_eq!(modo_falado("modo ação", lalia_core::Lingua::Pt), None);
    }
}

/// Notify the visible recording overlay that the input stream has delivered its
/// first sample chunk. Audio feedback uses the same backend readiness signal,
/// but this targeted event is skipped when overlays are disabled.
pub fn emit_recording_ready(app_handle: &AppHandle) {
    if !OVERLAY_ENABLED.load(Ordering::Relaxed) {
        return;
    }

    // Showing the overlay is also queued onto the main thread. Queue readiness
    // there as well so a very fast always-on stream cannot overtake show-overlay
    // and then get reset back to the arming state by the frontend.
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        let _ = handle.emit_to("recording_overlay", "recording-ready", ());
    });
}

/// Shows the recording overlay window with fade-in animation
pub fn show_recording_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "recording");
}

/// Shows the larger streaming overlay that displays live transcription text
pub fn show_streaming_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "streaming");
}

/// Shows the transcribing overlay window
pub fn show_transcribing_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "transcribing");
}

/// Shows the processing overlay window
pub fn show_processing_overlay(app_handle: &AppHandle) {
    show_overlay_state(app_handle, "processing");
}

/// Shows `notice` in place of the session's overlay and fades it after
/// [`NOTICE_HOLD`] unless something newer has shown. With the overlay off, it
/// still hides the session's overlay in case the setting changed mid-session.
pub fn show_overlay_notice(app_handle: &AppHandle, notice: &Notice) {
    if !OVERLAY_ENABLED.load(Ordering::Relaxed) {
        hide_recording_overlay(app_handle);
        return;
    }
    OVERLAY_SESSION_SHOWING.store(false, Ordering::SeqCst);

    let state = notice_state(OVERLAY_SESSION_LIVE.load(Ordering::SeqCst));
    let handle = app_handle.clone();
    let notice = notice.clone();
    // On the main thread for the same reason as show_overlay_state.
    let _ = app_handle.run_on_main_thread(move || {
        let _ = handle.emit_to("recording_overlay", "overlay-notice", notice);
        show_overlay_state_on_main(&handle, state);

        let generation = OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst);
        OVERLAY_NOTICE_GENERATION.store(generation, Ordering::SeqCst);
        std::thread::spawn(move || {
            std::thread::sleep(NOTICE_HOLD);
            if OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst) == generation {
                hide_recording_overlay(&handle);
            }
        });
    });
}

/// Hides the notice early, unless a new session has replaced it.
pub fn dismiss_overlay_notice(app_handle: &AppHandle) {
    let shown = OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst);
    if OVERLAY_NOTICE_GENERATION.load(Ordering::SeqCst) == shown {
        hide_recording_overlay(app_handle);
    }
}

pub fn is_session_showing() -> bool {
    OVERLAY_SESSION_SHOWING.load(Ordering::SeqCst)
}

/// Aplica o tamanho atual (com ou sem o menu de modos) à janela já aberta.
fn redimensionar_janela(app_handle: &AppHandle) {
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        let Some(janela) = handle.get_webview_window("recording_overlay") else {
            return;
        };
        let estado = if OVERLAY_SESSION_LIVE.load(Ordering::SeqCst) {
            "streaming"
        } else {
            "recording"
        };
        let (w, h) = overlay_dimensions(estado);
        #[cfg(target_os = "linux")]
        if LAYER_SHELL_ACTIVE.load(Ordering::SeqCst) {
            let posicao = settings::get_settings(&handle).overlay_position;
            if let Ok(gtk_window) = janela.gtk_window() {
                configure_layer_shell_surface(&gtk_window, posicao, w, h);
            }
            return;
        }
        #[cfg(target_os = "windows")]
        if let Err(e) = place_windows_overlay(&handle, &janela, w, h) {
            log::error!("Failed to resize recording overlay: {e}");
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = janela.set_size(tauri::Size::Logical(tauri::LogicalSize {
                width: w,
                height: h,
            }));
            if let Some((x, y)) = calculate_overlay_position(&handle, w, h) {
                let _ =
                    janela.set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
            }
        }
    });
}

/// Updates the overlay window position based on current settings
pub fn update_overlay_position(app_handle: &AppHandle) {
    // Positioning queries monitors/cursor (GDK/Xlib on Linux) and moves the
    // window, so it must run on the main thread — see show_overlay_state.
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || update_overlay_position_on_main(&handle));
}

fn update_overlay_position_on_main(app_handle: &AppHandle) {
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        #[cfg(target_os = "linux")]
        if LAYER_SHELL_ACTIVE.load(Ordering::SeqCst) {
            let position = settings::get_settings(app_handle).overlay_position;
            match overlay_window.gtk_window() {
                Ok(gtk_window) => configure_layer_shell_position(&gtk_window, position),
                Err(error) => log::error!("Failed to access GTK overlay window: {error}"),
            }
            return;
        }

        #[cfg(target_os = "windows")]
        {
            let state = if WINDOWS_OVERLAY_IS_STREAMING.load(Ordering::Relaxed) {
                "streaming"
            } else {
                "recording"
            };
            let (width, height) = overlay_dimensions(state);
            if let Err(error) = place_windows_overlay(app_handle, &overlay_window, width, height) {
                log::error!("Failed to update recording overlay position: {error}");
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            // Use the window's current size so centering stays correct whether the
            // overlay is in compact or streaming layout.
            let (width, height) = current_overlay_logical_size(&overlay_window)
                .unwrap_or((OVERLAY_WIDTH, OVERLAY_HEIGHT));
            if let Some((x, y)) = calculate_overlay_position(app_handle, width, height) {
                let _ = overlay_window
                    .set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
            }
        }
    }
}

/// Generation counter bumped every time the overlay is shown. The delayed
/// `hide()` below only unmaps the window if no show happened after it was
/// scheduled, so a hide left over from a finished transcription can never
/// take down the overlay of a session that started in the meantime — e.g. a
/// press the coordinator remembered while the pipeline was busy and started
/// the instant it drained, well inside the 300 ms hide delay.
static OVERLAY_SHOW_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The show generation of the latest notice; it's on screen while this matches
/// `OVERLAY_SHOW_GENERATION`.
static OVERLAY_NOTICE_GENERATION: AtomicU64 = AtomicU64::new(u64::MAX);

/// Set while the overlay shows a recording or transcribing session.
static OVERLAY_SESSION_SHOWING: AtomicBool = AtomicBool::new(false);

/// Whether the overlay's current session uses the Live window. The style alone
/// can't say: a model that doesn't stream gets the compact pill under Live too.
static OVERLAY_SESSION_LIVE: AtomicBool = AtomicBool::new(false);

/// Hides the recording overlay window with fade-out animation
pub fn hide_recording_overlay(app_handle: &AppHandle) {
    OVERLAY_SESSION_SHOWING.store(false, Ordering::SeqCst);
    OVERLAY_SESSION_LIVE.store(false, Ordering::SeqCst);
    // Always hide the overlay regardless of settings - if setting was changed while recording,
    // we still want to hide it properly
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        // Snapshot before doing anything observable, so any show that lands
        // after this point invalidates the delayed hide below.
        let scheduled_at = OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst);
        // Emit event to trigger fade-out animation
        let _ = overlay_window.emit("hide-overlay", ());
        // Hide the window after a short delay to allow animation to complete,
        // unless a newer session has shown the overlay again by then.
        let window_clone = overlay_window.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            if OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst) != scheduled_at {
                log::debug!("Skipping stale overlay hide: a newer session is showing the overlay");
                return;
            }
            let _ = window_clone.hide();
        });
    }
}

// Cached "overlay is enabled" flag, kept in sync with overlay_style. Avoids
// reading the Tauri store on every audio callback (~24 Hz during recording).
// Defaults to false so the audio path doesn't emit until lib.rs::setup
// populates the cache from initial settings.
static OVERLAY_ENABLED: AtomicBool = AtomicBool::new(false);

/// Tracks whether gtk-layer-shell was successfully initialized (Linux only).
/// Used to skip layer-shell calls when the window is a regular fallback.
#[cfg(target_os = "linux")]
static LAYER_SHELL_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Update the cached overlay-enabled flag. Called from `lib.rs` at
/// startup after settings load, and from `change_overlay_style_setting`
/// whenever the user changes whether the overlay is shown.
pub fn update_overlay_enabled_cache(enabled: bool) {
    OVERLAY_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn emit_levels(app_handle: &AppHandle, levels: &[f32]) {
    // Skip emission when the overlay is disabled. The recording_overlay
    // window is created at boot regardless of overlay_style, so without this
    // guard a hidden overlay's WebKit subprocess still
    // processes every event. Each event drives some kind of WebKit
    // C++ allocation that accumulates without bound (mechanism not
    // directly characterized; see issue #1279 for the investigation).
    // For users with `overlay_style: none` (the Linux default) this skip
    // eliminates the upstream driver of that accumulation.
    if !OVERLAY_ENABLED.load(Ordering::Relaxed) {
        return;
    }

    // Throttle to ~30 FPS. Even with the overlay enabled, the raw audio
    // callback fires far faster than the UI needs; capping emission rate
    // cuts the per-frame `eval_script`/IPC volume that drives the wry
    // memory growth in issue #1279 (upstream tauri-apps/wry#1489).
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let last = LAST_MIC_LEVEL_EMIT.load(Ordering::Relaxed);
    if now.saturating_sub(last) < EMIT_THROTTLE_MS {
        return;
    }
    LAST_MIC_LEVEL_EMIT.store(now, Ordering::Relaxed);

    // Target only the overlay window. In Tauri 2 both `AppHandle::emit`
    // and `WebviewWindow::emit` broadcast to all webviews; Tauri's
    // listener filter then skips webviews with no registered listener
    // for the event, so the settings webview never received `mic-level`.
    // But the previous dual-call pattern still produced two `eval_script`
    // calls to the overlay per audio callback (one from each .emit()).
    // `emit_to` with the overlay's window label produces a single
    // eval_script call per callback, cutting the per-callback WebKit
    // dispatch work in half.
    let _ = app_handle.emit_to("recording_overlay", "mic-level", levels);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_keeps_the_size_of_its_session() {
        for (session, live) in [("streaming", true), ("recording", false)] {
            assert_eq!(
                overlay_dimensions(notice_state(is_live_state(session))),
                overlay_dimensions(session)
            );
            assert_eq!(is_live_state(session), live);
        }
    }

    #[test]
    fn monitor_hit_test_uses_half_open_physical_bounds() {
        let position = PhysicalPosition::new(-2560, -200);
        let size = PhysicalSize::new(2560, 1440);

        assert!(is_mouse_within_monitor((-2560, -200), &position, &size));
        assert!(is_mouse_within_monitor((-1, 1239), &position, &size));
        assert!(!is_mouse_within_monitor((0, 0), &position, &size));
        assert!(!is_mouse_within_monitor((-1, 1240), &position, &size));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_cursor_hit_test_does_not_scale_physical_monitor_bounds() {
        let position = PhysicalPosition::new(1920, 0);
        let size = PhysicalSize::new(3840, 2160);
        let cursor = (5000, 1000);

        assert!(is_mouse_within_monitor(cursor, &position, &size));

        // This is the old mixed-coordinate comparison. It excludes a cursor
        // that is visibly inside a secondary display running at 150%.
        let scale = 1.5;
        let logical_position = PhysicalPosition::new(
            (position.x as f64 / scale) as i32,
            (position.y as f64 / scale) as i32,
        );
        let logical_size = PhysicalSize::new(
            (size.width as f64 / scale) as u32,
            (size.height as f64 / scale) as u32,
        );
        assert!(!is_mouse_within_monitor(
            cursor,
            &logical_position,
            &logical_size
        ));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_overlay_bounds_use_destination_monitor_scale() {
        let monitor_position = PhysicalPosition::new(1920, 0);
        let monitor_size = PhysicalSize::new(3840, 2160);

        assert_eq!(
            windows_overlay_bounds(
                monitor_position,
                monitor_size,
                1.5,
                1.0,
                OVERLAY_WIDTH,
                OVERLAY_HEIGHT,
                OverlayPosition::Bottom,
            ),
            (3641, 2025, 399, 75)
        );
        assert_eq!(
            windows_overlay_bounds(
                monitor_position,
                monitor_size,
                1.5,
                1.0,
                OVERLAY_WIDTH,
                OVERLAY_HEIGHT,
                OverlayPosition::Top,
            ),
            (3641, 6, 399, 75)
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_overlay_bounds_support_negative_monitor_origins() {
        assert_eq!(
            windows_overlay_bounds(
                PhysicalPosition::new(-2560, -200),
                PhysicalSize::new(2560, 1440),
                1.25,
                1.0,
                OVERLAY_STREAM_WIDTH,
                OVERLAY_STREAM_HEIGHT,
                OverlayPosition::Bottom,
            ),
            (-1530, 1040, 500, 150)
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_overlay_bounds_grow_with_text_scale_without_moving_the_anchored_edge() {
        let monitor_position = PhysicalPosition::new(-2560, -200);
        let monitor_size = PhysicalSize::new(2560, 1440);

        let (x, y, width, height) = windows_overlay_bounds(
            monitor_position,
            monitor_size,
            1.25,
            1.1,
            OVERLAY_STREAM_WIDTH,
            OVERLAY_STREAM_HEIGHT,
            OverlayPosition::Bottom,
        );
        // 400x120 logical at 1.25 DPI x 1.1 text, still centered horizontally.
        assert_eq!((x, y, width, height), (-1555, 1025, 550, 165));
        // Bottom edge unchanged from the 1.0 case above (1040 + 150).
        assert_eq!(y + height, 1190);

        let (_, top_y, _, _) = windows_overlay_bounds(
            monitor_position,
            monitor_size,
            1.25,
            1.1,
            OVERLAY_STREAM_WIDTH,
            OVERLAY_STREAM_HEIGHT,
            OverlayPosition::Top,
        );
        // Top offset rides the DPI scale alone, so the top edge doesn't move.
        assert_eq!(top_y, -195);
    }
}
