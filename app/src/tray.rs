//! macOS menu bar (status bar / tray) icon and quick menu for background residency.
//! Routes window restoration and clean quit requests through `crate::lifecycle`.

use crate::lifecycle;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{App, Runtime};

const TRAY_ID: &str = "tearoom-tray";
const MENU_OPEN: &str = "tray_open";
const MENU_STATUS: &str = "tray_status";
const MENU_QUIT: &str = "tray_quit";

const TRAY_ICON_BYTES: &[u8] = include_bytes!("../icons/tray-template.png");

/// Registers the menu bar icon and its quick menu on desktop launches.
pub(crate) fn setup<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, MENU_OPEN, "Open Tearoom", true, None::<&str>)?;
    let status = MenuItem::with_id(
        app,
        MENU_STATUS,
        "Running in background",
        false,
        None::<&str>,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit Tearoom", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &status, &separator, &quit])?;

    let icon = Image::from_bytes(TRAY_ICON_BYTES)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("Tearoom")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id.as_ref() {
            MENU_OPEN => lifecycle::show_main_window(app),
            MENU_QUIT => lifecycle::request_quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                lifecycle::show_main_window(tray.app_handle());
            }
        });

    #[cfg(target_os = "macos")]
    {
        builder = builder.icon_as_template(true);
    }

    builder.build(app)?;
    Ok(())
}
