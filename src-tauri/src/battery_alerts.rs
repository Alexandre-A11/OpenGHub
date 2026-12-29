//! Evaluate the readings already cached by HID++, AULA and JBL.
use crate::hidpp::features::{BatteryState, ChargeStatus};
use crate::{i18n, sandbox};
use ashpd::desktop::notification::{Notification, NotificationProxy, Priority};
use ashpd::zbus::{self, zvariant::Value};
use std::collections::HashMap;
use tauri::Emitter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Low,
    Critical,
}

#[derive(Default)]
pub struct Alerts {
    sent: HashMap<String, Level>,
}

impl Alerts {
    fn observe(
        &mut self,
        id: &str,
        battery: &BatteryState,
        low: u8,
        critical: u8,
    ) -> Option<Level> {
        let percent = battery.percentage;
        if battery.status == ChargeStatus::Error || (battery.approximate && percent == 0) {
            return None;
        }
        // A bouncing gauge or brief reconnect must not re-arm an alert.
        if percent >= low.saturating_add(5) || battery.status == ChargeStatus::Full {
            self.sent.remove(id);
            return None;
        }
        if battery.status != ChargeStatus::Discharging || percent > low {
            return None;
        }
        let level = if percent <= critical {
            Level::Critical
        } else {
            Level::Low
        };
        match self.sent.get(id) {
            Some(Level::Critical) => return None,
            Some(Level::Low) if level == Level::Low => return None,
            _ => {}
        }
        self.sent.insert(id.to_owned(), level);
        Some(level)
    }

    pub fn check(
        &mut self,
        app: &tauri::AppHandle,
        thresholds: Option<(u8, u8)>,
        readings: Vec<(String, String, BatteryState)>,
    ) {
        let Some((low, critical)) = thresholds else {
            self.sent.clear();
            return;
        };
        for (id, name, battery) in readings {
            let Some(level) = self.observe(&id, &battery, low, critical) else {
                continue;
            };
            let title = i18n::tr(match level {
                Level::Low => "Low battery",
                Level::Critical => "Critical battery",
            });
            let body = format!("{name} · {}", i18n::battery_value(&battery));
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let critical = level == Level::Critical;
                let icon = if critical { "battery-caution" } else { "battery-low" };
                if let Err(e) = notify(&format!("battery-{id}"), &title, &body, critical, icon).await {
                    log::warn!("desktop notification unavailable: {e}");
                    let _ = app.emit("battery-alert", format!("{title} · {body}"));
                }
            });
        }
    }
}

/// Shows a desktop notification, through the portal under Flatpak.
pub(crate) async fn notify(
    key: &str,
    title: &str,
    body: &str,
    critical: bool,
    icon: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if sandbox::in_flatpak() {
        let notification = Notification::new(title).body(body).priority(if critical {
            Priority::High
        } else {
            Priority::Normal
        });
        NotificationProxy::new()
            .await?
            .add_notification(key, notification)
            .await?;
    } else {
        let bus = zbus::Connection::session().await?;
        let service = zbus::Proxy::new(
            &bus,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
        .await?;
        let hints = HashMap::from([("urgency", Value::from(if critical { 2u8 } else { 1u8 }))]);
        let actions: Vec<&str> = Vec::new();
        let _: u32 = service
            .call(
                "Notify",
                &(
                    "OpenGHub Plus",
                    0u32,
                    icon,
                    title,
                    body,
                    actions,
                    hints,
                    -1i32,
                ),
            )
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(percentage: u8) -> BatteryState {
        BatteryState {
            percentage,
            approximate: false,
            status: ChargeStatus::Discharging,
            charge_level: None,
            level_count: None,
            voltage_mv: None,
        }
    }

    #[test]
    fn warns_once_per_level_and_device_until_recovery() {
        let mut alerts = Alerts::default();
        for (percent, expected) in [
            (21, None),
            (20, Some(Level::Low)),
            (20, None),
            (22, None),
            (19, None),
            (10, Some(Level::Critical)),
            (5, None),
            (15, None),
            (24, None),
            (9, None),
            (25, None),
            (20, Some(Level::Low)),
        ] {
            assert_eq!(alerts.observe("mouse", &reading(percent), 20, 10), expected);
        }
        assert_eq!(
            alerts.observe("headset", &reading(7), 20, 10),
            Some(Level::Critical)
        );
        assert_eq!(alerts.observe("headset", &reading(8), 20, 10), None);
    }

    #[test]
    fn ignores_charging_and_missing_levels_and_respects_custom_limits() {
        let mut alerts = Alerts::default();
        for status in [
            ChargeStatus::Charging,
            ChargeStatus::ChargingFull,
            ChargeStatus::SlowCharging,
            ChargeStatus::Error,
            ChargeStatus::Unknown,
        ] {
            assert_eq!(
                alerts.observe(
                    "kbd",
                    &BatteryState {
                        status,
                        ..reading(5)
                    },
                    30,
                    15
                ),
                None
            );
        }
        assert_eq!(
            alerts.observe(
                "kbd",
                &BatteryState {
                    approximate: true,
                    ..reading(0)
                },
                30,
                15
            ),
            None
        );
        assert_eq!(
            alerts.observe("kbd", &reading(29), 30, 15),
            Some(Level::Low)
        );
        assert_eq!(
            alerts.observe("kbd", &reading(15), 30, 15),
            Some(Level::Critical)
        );
    }
}
