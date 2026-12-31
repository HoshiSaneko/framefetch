//! What the desktop itself provides: tray icon, notifications and the clipboard.
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开拾帧", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("拾帧")
        .menu(&Menu::with_items(app, &[&open, &quit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "quit" => app.exit(0),
            _ => (),
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() { tray = tray.icon(icon.clone()); }
    tray.build(app)?;
    Ok(())
}

/// Best effort: a missing notification must never disturb a download.
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    if let Err(error) = platform::notify(app, title, body) {
        crate::logging::write(format!("[notify] {error}"));
    }
}

pub fn clipboard_text() -> Option<String> { platform::clipboard_text() }

#[cfg(windows)]
mod platform {
    use tauri::AppHandle;
    use windows::{
        core::{Interface, HSTRING, PCWSTR},
        Data::Xml::Dom::XmlDocument,
        Foundation::TypedEventHandler,
        Win32::{
            Foundation::HGLOBAL,
            System::{
                DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
                Memory::{GlobalLock, GlobalSize, GlobalUnlock},
                Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ},
            },
        },
        UI::Notifications::{ToastNotification, ToastNotificationManager},
    };

    pub fn notify(app: &AppHandle, title: &str, body: &str) -> windows::core::Result<()> {
        let id = HSTRING::from(app.config().identifier.as_str());
        // Windows only shows notifications of apps it knows by name.
        let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{id}"));
        let name = HSTRING::from("拾帧");
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, &key, windows::core::w!("DisplayName"), REG_SZ.0,
                Some(name.as_ptr().cast()), (name.len() as u32 + 1) * 2).ok()?;
        }
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from("<toast><visual><binding template=\"ToastGeneric\"><text/><text/></binding></visual></toast>"))?;
        let texts = xml.GetElementsByTagName(&HSTRING::from("text"))?;
        for (index, value) in [title, body].into_iter().enumerate() {
            // Set as text so names containing markup stay plain text.
            texts.Item(index as u32)?.cast::<windows::Data::Xml::Dom::IXmlNodeSerializer>()?.SetInnerText(&HSTRING::from(value))?;
        }
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        let app = app.clone();
        toast.Activated(&TypedEventHandler::new(move |_, _| { super::show_window(&app); Ok(()) }))?;
        ToastNotificationManager::CreateToastNotifierWithId(&id)?.Show(&toast)
    }

    pub fn clipboard_text() -> Option<String> {
        const CF_UNICODETEXT: u32 = 13;
        unsafe {
            OpenClipboard(None).ok()?;
            let text = (|| {
                let memory = HGLOBAL(GetClipboardData(CF_UNICODETEXT).ok()?.0);
                let data = PCWSTR(GlobalLock(memory).cast());
                if data.is_null() { return None; }
                // The block may be larger than the text; never read past either end.
                let units = std::slice::from_raw_parts(data.as_ptr(), (GlobalSize(memory) / 2).min(1 << 20));
                let end = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
                let text = String::from_utf16_lossy(&units[..end]);
                let _ = GlobalUnlock(memory);
                Some(text)
            })();
            let _ = CloseClipboard();
            text
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::process::Command;
    use tauri::AppHandle;

    pub fn notify(_: &AppHandle, title: &str, body: &str) -> std::io::Result<()> {
        // Values travel as arguments, never as script text.
        let script = "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run";
        Command::new("osascript").args(["-e", script, title, body]).spawn().map(|_| ())
    }

    pub fn clipboard_text() -> Option<String> {
        let output = Command::new("pbpaste").env("LANG", "en_US.UTF-8").output().ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    }
}
