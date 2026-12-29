//! Tells the user what the app is busy with, and how it went.
//!
//! Work in progress goes to the interface, which shows it only when it takes
//! long enough to notice. A result worth knowing goes to the interface when
//! the window is on screen, and to the desktop's notifications when it is not.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use tauri::{Emitter, Manager};

use crate::{battery_alerts, i18n, profiles::Store};

/// `{ key, label, subject, active }`: work started or ended.
pub const EVENT_ACTIVITY: &str = "activity";
/// `{ message, tone }`: a result, already in the interface language.
pub const EVENT_NOTICE: &str = "notice";

static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Activity {
    key: u64,
    /// English text; the interface translates it.
    label: &'static str,
    /// The device or profile concerned, if one.
    subject: Option<String>,
    active: bool,
}

/// Work in progress. Dropping it says the work ended, however it ended.
pub struct Busy {
    app: tauri::AppHandle,
    activity: Activity,
}

pub fn start(app: &tauri::AppHandle, label: &'static str, subject: Option<String>) -> Busy {
    let activity = Activity { key: NEXT_KEY.fetch_add(1, Ordering::Relaxed), label, subject, active: true };
    let _ = app.emit(EVENT_ACTIVITY, &activity);
    Busy { app: app.clone(), activity }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.activity.active = false;
        let _ = self.app.emit(EVENT_ACTIVITY, &self.activity);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Success,
    Error,
}

/// Reports a result where the user is looking. `key` groups notifications
/// about the same thing; `title` is English, `body` is shown as it is.
pub fn announce(app: &tauri::AppHandle, key: &str, title: &str, body: &str, tone: Tone) {
    let title = i18n::tr(title);
    let on_screen = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false));
    if on_screen {
        emit_notice(app, &title, body, tone);
        return;
    }
    if !app.state::<Store>().get().settings.show_activity_notifications {
        return;
    }
    let (app, key, body) = (app.clone(), key.to_owned(), body.to_owned());
    tauri::async_runtime::spawn(async move {
        let icon = if tone == Tone::Error { "dialog-warning" } else { "input-mouse" };
        if let Err(e) = battery_alerts::notify(&key, &title, &body, false, icon).await {
            log::warn!("desktop notification unavailable: {e}");
            emit_notice(&app, &title, &body, tone);
        }
    });
}

fn emit_notice(app: &tauri::AppHandle, title: &str, body: &str, tone: Tone) {
    let tone = if tone == Tone::Error { "error" } else { "success" };
    let _ = app.emit(EVENT_NOTICE, serde_json::json!({ "message": format!("{title} · {body}"), "tone": tone }));
}
