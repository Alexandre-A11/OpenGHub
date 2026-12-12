//! Interface language for the text the backend shows itself (the tray menu).
//! It shares the interface's tables: text is written in English and looked up
//! in `src/lib/locales/<language>.json`, falling back to the English text.
//!
//! The language starts from the session's locale (`LC_ALL`, `LC_MESSAGES`,
//! `LANG`) and follows the interface once it reports its choice.

use std::collections::HashMap;
use std::sync::OnceLock;

use parking_lot::RwLock;

static LANGUAGE: RwLock<Option<String>> = RwLock::new(None);

fn pt_br() -> &'static HashMap<String, String> {
    static TABLE: OnceLock<HashMap<String, String>> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(include_str!("../../src/lib/locales/pt-BR.json")).unwrap_or_default())
}

/// The language a locale name such as `pt_BR.UTF-8` asks for.
fn from_locale(locale: &str) -> &'static str {
    if locale.to_ascii_lowercase().starts_with("pt") {
        "pt-BR"
    } else {
        "en"
    }
}

fn session_language() -> &'static str {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty() && s != "C" && s != "POSIX"))
        .map(|l| from_locale(&l))
        .unwrap_or("en")
}

/// The language in use.
pub fn language() -> String {
    LANGUAGE.read().clone().unwrap_or_else(|| session_language().to_string())
}

/// Sets the language (`en`, `pt-BR`; anything else reads as English).
/// True when it changed.
pub fn set_language(language: &str) -> bool {
    let lang = if language.starts_with("pt") { "pt-BR" } else { "en" };
    let mut cur = LANGUAGE.write();
    let changed = cur.as_deref() != Some(lang);
    *cur = Some(lang.to_string());
    changed
}

/// Same four charge bands as the dashboard.
pub fn battery_value(battery: &crate::hidpp::features::BatteryState) -> String {
    match battery.charge_level {
        Some(1) => tr("Critical charge"),
        Some(2) => tr("Low charge"),
        Some(3) => tr("Normal charge"),
        Some(4) => tr("High charge"),
        _ if battery.approximate && battery.percentage == 0 && battery.voltage_mv.is_none() => tr("Unknown"),
        _ if battery.approximate => format!("≈{}%", battery.percentage),
        _ => format!("{}%", battery.percentage),
    }
}

/// `text` in the interface language.
pub fn tr(text: &str) -> String {
    if language() == "pt-BR" {
        if let Some(t) = pt_br().get(text) {
            return t.clone();
        }
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_parses_and_locales_map_to_languages() {
        assert!(pt_br().len() > 100, "pt-BR.json did not parse");
        assert_eq!(pt_br().get("Devices").map(String::as_str), Some("Dispositivos"));
        assert_eq!(from_locale("pt_BR.UTF-8"), "pt-BR");
        assert_eq!(from_locale("en_US.UTF-8"), "en");
    }
}
