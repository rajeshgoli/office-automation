//! Sensor health: notice when a sensor goes quiet or its battery runs low.
//!
//! A sensor that stops reporting looks exactly like an empty, still room, so
//! without this a dead motion sensor silently degrades presence detection.

use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};

use crate::status::AppNotification;

/// YoLink reports battery on a 0-4 scale; at or below this it needs replacing.
pub const LOW_BATTERY_LEVEL: i64 = 1;

/// What the server last heard from one sensor.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SensorReport {
    /// Unix seconds of the last report, if any.
    pub last_report_at: Option<f64>,
    /// Battery level (0-4) from the last report that carried one.
    pub battery: Option<i64>,
    /// Unix seconds when the battery was first reported low in the current
    /// low stretch; a report above the low level ends the stretch.
    pub battery_low_since: Option<f64>,
}

impl SensorReport {
    /// Record a report at `now`, with its battery level if it carried one.
    pub fn record(&mut self, now: f64, battery: Option<i64>) {
        self.last_report_at = Some(now);
        if let Some(battery) = battery {
            self.battery = Some(battery);
            if battery <= LOW_BATTERY_LEVEL {
                self.battery_low_since.get_or_insert(now);
            } else {
                self.battery_low_since = None;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SensorCheck {
    /// Stable key, e.g. "motion".
    pub sensor: &'static str,
    /// Human label, e.g. "Motion".
    pub label: &'static str,
    pub report: SensorReport,
    pub stale_after_seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SensorHealthStatus {
    pub sensor: String,
    pub label: String,
    /// Local time of the last report, `%Y-%m-%dT%H:%M:%S`.
    pub last_report_at: Option<String>,
    pub battery: Option<i64>,
    pub stale: bool,
    pub battery_low: bool,
}

/// Evaluate each sensor. `monitoring_since` is when the server started
/// listening: a sensor that has never reported counts as stale once it has
/// been silent that long since then.
pub fn evaluate(
    checks: &[SensorCheck],
    monitoring_since: f64,
    now: f64,
) -> (Vec<SensorHealthStatus>, Vec<AppNotification>) {
    let mut statuses = Vec::with_capacity(checks.len());
    let mut notifications = Vec::new();

    for check in checks {
        let report = check.report;
        let silent_since = report.last_report_at.unwrap_or(monitoring_since);
        let silent_seconds = now - silent_since;
        let stale = silent_seconds > check.stale_after_seconds;
        let battery_low = report
            .battery
            .is_some_and(|battery| battery <= LOW_BATTERY_LEVEL);

        if stale {
            notifications.push(stale_notification(check, silent_seconds));
        } else if battery_low {
            notifications.push(battery_notification(
                check,
                report.battery.expect("battery checked"),
                report.battery_low_since.unwrap_or(now),
            ));
        }

        statuses.push(SensorHealthStatus {
            sensor: check.sensor.to_string(),
            label: check.label.to_string(),
            last_report_at: report.last_report_at.and_then(local_timestamp),
            battery: report.battery,
            stale,
            battery_low,
        });
    }

    (statuses, notifications)
}

fn stale_notification(check: &SensorCheck, silent_seconds: f64) -> AppNotification {
    let since = match check.report.last_report_at.and_then(local_display) {
        Some(when) => format!("since {when}"),
        None => "since the server started".to_string(),
    };
    let hours = (silent_seconds / 3600.0).floor() as i64;
    let what = match check.sensor {
        "motion" => "Presence falls back to Mac activity and the door alone until it is back.",
        "door" | "window" => "Departures and the open-door safety interlock can't see it.",
        _ => "Ventilation and heating run without fresh readings.",
    };
    let fix = if check.sensor == "air_quality" {
        "Check that the Qingping is powered and on Wi-Fi."
    } else {
        "Check its battery and the YoLink hub."
    };
    // Keyed on the last report, so a new outage shows again after dismissal.
    let key = check
        .report
        .last_report_at
        .map_or_else(|| "never".to_string(), |at| (at as i64).to_string());
    AppNotification {
        id: format!("sensor_stale:{}:{key}", check.sensor),
        notification_type: "sensor_stale".to_string(),
        severity: "warning".to_string(),
        title: format!("{} sensor not reporting", check.label),
        message: format!(
            "No report from the {} sensor {since} ({hours} h). {what} {fix}",
            check.label.to_ascii_lowercase()
        ),
        created_at: check.report.last_report_at.and_then(local_timestamp),
        active: true,
        runbook_path: None,
    }
}

fn battery_notification(check: &SensorCheck, battery: i64, low_since: f64) -> AppNotification {
    AppNotification {
        // Keyed on the low stretch and the level, so a further drop, or the
        // next stretch after a battery swap, shows again after dismissal.
        id: format!(
            "sensor_battery_low:{}:{}:{battery}",
            check.sensor, low_since as i64
        ),
        notification_type: "sensor_battery_low".to_string(),
        severity: if battery == 0 { "critical" } else { "warning" }.to_string(),
        title: format!("{} sensor battery low", check.label),
        message: format!(
            "The {} sensor reports battery {battery}/4. Replace it soon: when it runs out the sensor goes silent.",
            check.label.to_ascii_lowercase()
        ),
        created_at: local_timestamp(low_since),
        active: true,
        runbook_path: None,
    }
}

fn local_datetime(unix_seconds: f64) -> Option<chrono::DateTime<Local>> {
    Local
        .timestamp_millis_opt((unix_seconds * 1_000.0) as i64)
        .single()
}

fn local_timestamp(unix_seconds: f64) -> Option<String> {
    local_datetime(unix_seconds).map(|at| at.format("%Y-%m-%dT%H:%M:%S").to_string())
}

fn local_display(unix_seconds: f64) -> Option<String> {
    local_datetime(unix_seconds).map(|at| at.format("%b %-d %H:%M").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: f64 = 3_600.0;

    fn check(
        sensor: &'static str,
        last_report_at: Option<f64>,
        battery: Option<i64>,
    ) -> SensorCheck {
        SensorCheck {
            sensor,
            label: "Motion",
            report: SensorReport {
                last_report_at,
                battery,
                battery_low_since: battery
                    .filter(|battery| *battery <= LOW_BATTERY_LEVEL)
                    .and(last_report_at),
            },
            stale_after_seconds: 10.0 * HOUR,
        }
    }

    #[test]
    fn healthy_sensor_has_no_notification() {
        let now = 1_800_000_000.0;
        let (statuses, notifications) = evaluate(
            &[check("motion", Some(now - 4.0 * HOUR), Some(4))],
            now - 100.0 * HOUR,
            now,
        );
        assert!(notifications.is_empty());
        assert!(!statuses[0].stale);
        assert!(!statuses[0].battery_low);
    }

    #[test]
    fn silent_sensor_is_stale_with_an_outage_keyed_notification() {
        let now = 1_800_000_000.0;
        let last = now - 11.0 * HOUR;
        let (statuses, notifications) = evaluate(
            &[check("motion", Some(last), Some(1))],
            now - 100.0 * HOUR,
            now,
        );
        assert!(statuses[0].stale);
        // Stale wins over low battery: one notification per sensor.
        assert_eq!(notifications.len(), 1);
        assert_eq!(notifications[0].notification_type, "sensor_stale");
        assert_eq!(
            notifications[0].id,
            format!("sensor_stale:motion:{}", last as i64)
        );
        assert!(notifications[0].message.contains("(11 h)"));
    }

    #[test]
    fn low_battery_stretch_restarts_after_a_battery_swap() {
        let mut report = SensorReport::default();
        report.record(1_000.0, Some(1));
        report.record(2_000.0, Some(1));
        report.record(2_500.0, None);
        assert_eq!(report.battery_low_since, Some(1_000.0));
        report.record(3_000.0, Some(4));
        assert_eq!(report.battery_low_since, None);
        report.record(9_000.0, Some(1));
        assert_eq!(report.battery_low_since, Some(9_000.0));
    }

    #[test]
    fn low_battery_warns_and_zero_is_critical() {
        let now = 1_800_000_000.0;
        let (_, notifications) = evaluate(
            &[
                check("motion", Some(now - HOUR), Some(1)),
                check("door", Some(now - HOUR), Some(0)),
                check("window", Some(now - HOUR), Some(2)),
            ],
            now - 100.0 * HOUR,
            now,
        );
        assert_eq!(notifications.len(), 2);
        assert_eq!(
            notifications[0].id,
            format!("sensor_battery_low:motion:{}:1", (now - HOUR) as i64)
        );
        assert_eq!(notifications[0].severity, "warning");
        assert_eq!(
            notifications[1].id,
            format!("sensor_battery_low:door:{}:0", (now - HOUR) as i64)
        );
        assert_eq!(notifications[1].severity, "critical");
    }

    #[test]
    fn never_reported_sensor_goes_stale_only_after_the_window_since_startup() {
        let now = 1_800_000_000.0;
        let (statuses, notifications) = evaluate(&[check("motion", None, None)], now - HOUR, now);
        assert!(!statuses[0].stale);
        assert!(notifications.is_empty());

        let (statuses, notifications) =
            evaluate(&[check("motion", None, None)], now - 11.0 * HOUR, now);
        assert!(statuses[0].stale);
        assert_eq!(notifications[0].id, "sensor_stale:motion:never");
    }
}
