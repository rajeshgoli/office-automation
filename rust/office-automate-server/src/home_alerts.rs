//! What the house app should tell its phones about: the front door left
//! unlocked at night, a room with very stale or dusty air, an air monitor
//! that needs charging or has gone quiet, and a high pollen day.
//!
//! This is the pure rule set. `HomeState` tracks when each condition began,
//! which gives every occurrence a stable id, and a phone notifies once per
//! id.

use std::collections::HashSet;

use serde::Serialize;

use crate::{config::HomeAlertConfig, home::HomeSensorReading, pollen::PollenToday};

/// PM2.5 above this or PM10 above `DUSTY_PM10` is the EPA's "unhealthy for
/// sensitive groups" or worse; the tiles call it Dusty.
const DUSTY_PM25: i64 = 35;
const DUSTY_PM10: i64 = 154;
/// Dusty clears once both are back at or under these.
const DUSTY_CLEAR_PM25: i64 = 25;
const DUSTY_CLEAR_PM10: i64 = 100;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HomeAlert {
    /// Stable for one occurrence of the condition.
    pub id: String,
    /// door_unlocked, very_stale, dusty, battery_low, monitor_offline or
    /// pollen_high.
    pub kind: &'static str,
    pub zone_serial: Option<String>,
    pub title: String,
    pub body: String,
    /// Unix seconds the condition began, as far as the server saw.
    pub since: f64,
}

/// A condition that holds now. `key` names the condition; the caller turns
/// it into an id with the time it began.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertCondition {
    pub key: String,
    pub kind: &'static str,
    pub zone_serial: Option<String>,
    pub title: String,
    pub body: String,
}

pub struct DoorInput {
    pub locked: Option<bool>,
    pub state_changed_at: Option<i64>,
}

pub struct MonitorInput<'a> {
    pub mac: &'a str,
    /// The room it sits in, or its own name when it is not paired.
    pub label: &'a str,
    pub zone_serial: Option<&'a str>,
    pub reading: Option<&'a HomeSensorReading>,
}

pub struct RoomInput<'a> {
    pub serial: &'a str,
    pub name: &'a str,
    /// The paired monitor's reading, only when it is fresh.
    pub reading: Option<&'a HomeSensorReading>,
}

pub struct AlertInputs<'a> {
    pub now: f64,
    /// Local hour, 0-23.
    pub local_hour: u32,
    pub server_started_at: f64,
    pub door: Option<DoorInput>,
    pub monitors: Vec<MonitorInput<'a>>,
    pub rooms: Vec<RoomInput<'a>>,
    pub pollen: Option<&'a PollenToday>,
    pub pollen_alert_index: i64,
    /// Formats unix seconds as a local clock time.
    pub clock: &'a dyn Fn(f64) -> String,
}

pub fn is_night(config: &HomeAlertConfig, hour: u32) -> bool {
    let (start, end) = (config.night_start_hour, config.night_end_hour);
    if start == end {
        false
    } else if start < end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

pub fn evaluate(
    config: &HomeAlertConfig,
    inputs: &AlertInputs<'_>,
    active: &HashSet<String>,
) -> Vec<AlertCondition> {
    let mut alerts = Vec::new();
    let night = is_night(config, inputs.local_hour);

    if let Some(door) = &inputs.door
        && door.locked == Some(false)
        && night
    {
        let since = door.state_changed_at.map(|at| at as f64);
        let long_enough = since
            .is_none_or(|since| inputs.now - since >= config.door_unlocked_minutes as f64 * 60.0);
        if long_enough {
            alerts.push(AlertCondition {
                key: "door".to_string(),
                kind: "door_unlocked",
                zone_serial: None,
                title: "Front door is unlocked".to_string(),
                body: match since {
                    Some(since) => format!("Unlocked since {}.", (inputs.clock)(since)),
                    None => "It's unlocked and it's late.".to_string(),
                },
            });
        }
    }

    for room in &inputs.rooms {
        let Some(reading) = room.reading else {
            continue;
        };
        let stale_key = format!("stale-{}", room.serial);
        if let Some(ppm) = reading.co2_ppm {
            let threshold = if active.contains(&stale_key) {
                config.very_stale_clear_ppm
            } else {
                config.very_stale_ppm
            };
            if ppm >= threshold {
                alerts.push(AlertCondition {
                    key: stale_key,
                    kind: "very_stale",
                    zone_serial: Some(room.serial.to_string()),
                    title: format!("{}: the air is very stale", room.name),
                    body: format!("CO₂ is {ppm} ppm. Open a door or window for a few minutes."),
                });
            }
        }
        let dusty_key = format!("dusty-{}", room.serial);
        let pm25 = reading.pm25.unwrap_or(0);
        let pm10 = reading.pm10.unwrap_or(0);
        let dusty = if active.contains(&dusty_key) {
            pm25 > DUSTY_CLEAR_PM25 || pm10 > DUSTY_CLEAR_PM10
        } else {
            pm25 > DUSTY_PM25 || pm10 > DUSTY_PM10
        };
        if dusty && (reading.pm25.is_some() || reading.pm10.is_some()) {
            alerts.push(AlertCondition {
                key: dusty_key,
                kind: "dusty",
                zone_serial: Some(room.serial.to_string()),
                title: format!("{}: the air is dusty", room.name),
                body: format!("PM2.5 is {pm25} µg/m³. An air purifier on high would help."),
            });
        }
    }

    let offline_after = config.monitor_offline_minutes as f64 * 60.0;
    for monitor in &inputs.monitors {
        let zone_serial = monitor.zone_serial.map(str::to_string);
        let last_heard = monitor.reading.map(|reading| reading.received_at);
        let silent_since = last_heard.unwrap_or(inputs.server_started_at);
        if inputs.now - silent_since >= offline_after {
            alerts.push(AlertCondition {
                key: format!("offline-{}", monitor.mac),
                kind: "monitor_offline",
                zone_serial: zone_serial.clone(),
                title: format!("{} air monitor is offline", monitor.label),
                body: match last_heard {
                    Some(at) => format!(
                        "No reading since {}. Is it plugged in and on Wi-Fi?",
                        (inputs.clock)(at)
                    ),
                    None => "No reading yet. Is it plugged in and on Wi-Fi?".to_string(),
                },
            });
            continue;
        }
        let battery_key = format!("battery-{}", monitor.mac);
        if let Some(battery) = monitor.reading.and_then(|reading| reading.battery) {
            let threshold = if active.contains(&battery_key) {
                config.battery_clear_percent - 1
            } else {
                config.battery_low_percent
            };
            if battery <= threshold {
                alerts.push(AlertCondition {
                    key: battery_key,
                    kind: "battery_low",
                    zone_serial,
                    title: format!("{} air monitor needs charging", monitor.label),
                    body: format!("Battery is at {battery}%."),
                });
            }
        }
    }

    if let Some(pollen) = inputs.pollen
        && !night
        && pollen
            .max_index()
            .is_some_and(|index| index >= inputs.pollen_alert_index)
    {
        let high: Vec<String> = pollen
            .types
            .iter()
            .filter(|level| {
                level
                    .index
                    .is_some_and(|index| index >= inputs.pollen_alert_index)
            })
            .map(|level| {
                let category = level.category.as_deref().unwrap_or("high").to_lowercase();
                format!("{} pollen is {category}", level.name)
            })
            .collect();
        let mut body = format!("{}.", high.join(", "));
        if !pollen.plants.is_empty() {
            let plants: Vec<&str> = pollen
                .plants
                .iter()
                .take(3)
                .map(|plant| plant.name.as_str())
                .collect();
            body.push_str(&format!(" Mostly {}.", plants.join(", ")));
        }
        alerts.push(AlertCondition {
            key: format!("pollen-{}", pollen.date),
            kind: "pollen_high",
            zone_serial: None,
            title: "High pollen today".to_string(),
            body,
        });
    }

    alerts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pollen::PollenLevel;

    fn config() -> HomeAlertConfig {
        HomeAlertConfig::default()
    }

    fn reading(co2: i64, pm25: i64, battery: i64, at: f64) -> HomeSensorReading {
        HomeSensorReading {
            temp_c: Some(20.0),
            humidity: Some(40.0),
            co2_ppm: Some(co2),
            pm25: Some(pm25),
            pm10: Some(pm25),
            battery: Some(battery),
            received_at: at,
        }
    }

    fn clock(at: f64) -> String {
        format!("t{at}")
    }

    fn inputs<'a>(hour: u32, now: f64) -> AlertInputs<'a> {
        AlertInputs {
            now,
            local_hour: hour,
            server_started_at: 0.0,
            door: None,
            monitors: Vec::new(),
            rooms: Vec::new(),
            pollen: None,
            pollen_alert_index: 4,
            clock: &clock,
        }
    }

    fn kinds(alerts: &[AlertCondition]) -> Vec<&'static str> {
        alerts.iter().map(|alert| alert.kind).collect()
    }

    #[test]
    fn night_wraps_past_midnight() {
        let config = config();
        assert!(is_night(&config, 22));
        assert!(is_night(&config, 3));
        assert!(!is_night(&config, 6));
        assert!(!is_night(&config, 21));
    }

    #[test]
    fn the_door_alerts_only_at_night_after_a_while_unlocked() {
        let config = config();
        let none = HashSet::new();
        let now = 100_000.0;
        let door = |changed: f64| DoorInput {
            locked: Some(false),
            state_changed_at: Some(changed as i64),
        };
        let mut day = inputs(14, now);
        day.door = Some(door(now - 3600.0));
        assert!(evaluate(&config, &day, &none).is_empty());

        let mut just_now = inputs(23, now);
        just_now.door = Some(door(now - 60.0));
        assert!(evaluate(&config, &just_now, &none).is_empty());

        let mut left_open = inputs(23, now);
        left_open.door = Some(door(now - 11.0 * 60.0));
        let alerts = evaluate(&config, &left_open, &none);
        assert_eq!(kinds(&alerts), ["door_unlocked"]);
        assert_eq!(alerts[0].body, format!("Unlocked since t{}.", now - 660.0));

        let mut locked = inputs(23, now);
        locked.door = Some(DoorInput {
            locked: Some(true),
            state_changed_at: None,
        });
        assert!(evaluate(&config, &locked, &none).is_empty());
    }

    #[test]
    fn very_stale_and_dusty_have_hysteresis() {
        let config = config();
        let now = 1000.0;
        let check = |co2: i64, pm25: i64, active: &HashSet<String>| {
            let sample = reading(co2, pm25, 90, now);
            let mut input = inputs(12, now);
            input.rooms = vec![RoomInput {
                serial: "Z",
                name: "Den",
                reading: Some(&sample),
            }];
            kinds(&evaluate(&config, &input, active))
        };
        let none = HashSet::new();
        assert!(check(1800, 30, &none).is_empty());
        assert_eq!(check(2100, 40, &none), ["very_stale", "dusty"]);
        let active: HashSet<String> = ["stale-Z".to_string(), "dusty-Z".to_string()].into();
        assert_eq!(check(1800, 30, &active), ["very_stale", "dusty"]);
        assert!(check(1400, 20, &active).is_empty());
    }

    #[test]
    fn a_quiet_monitor_is_offline_and_a_low_battery_needs_charging() {
        let config = config();
        let now = 10_000.0;
        let none = HashSet::new();
        let low = reading(600, 5, 12, now - 60.0);
        let old = reading(600, 5, 80, now - 31.0 * 60.0);
        let mut input = inputs(12, now);
        input.monitors = vec![
            MonitorInput {
                mac: "A",
                label: "Den",
                zone_serial: Some("Z"),
                reading: Some(&low),
            },
            MonitorInput {
                mac: "B",
                label: "Study",
                zone_serial: None,
                reading: Some(&old),
            },
            MonitorInput {
                mac: "C",
                label: "Hall",
                zone_serial: None,
                reading: None,
            },
        ];
        let alerts = evaluate(&config, &input, &none);
        assert_eq!(
            kinds(&alerts),
            ["battery_low", "monitor_offline", "monitor_offline"]
        );
        assert_eq!(alerts[0].title, "Den air monitor needs charging");

        // Recharging clears the battery alert only once it is past 25%.
        let charging = reading(600, 5, 20, now - 60.0);
        input.monitors = vec![MonitorInput {
            mac: "A",
            label: "Den",
            zone_serial: Some("Z"),
            reading: Some(&charging),
        }];
        let active: HashSet<String> = ["battery-A".to_string()].into();
        assert_eq!(kinds(&evaluate(&config, &input, &active)), ["battery_low"]);
        assert!(evaluate(&config, &input, &none).is_empty());
    }

    #[test]
    fn high_pollen_alerts_once_a_day_and_not_at_night() {
        let config = config();
        let none = HashSet::new();
        let pollen = PollenToday {
            date: "2026-04-03".to_string(),
            types: vec![PollenLevel {
                code: "TREE".to_string(),
                name: "Tree".to_string(),
                index: Some(4),
                category: Some("High".to_string()),
                in_season: true,
            }],
            plants: vec![PollenLevel {
                code: "OAK".to_string(),
                name: "Oak".to_string(),
                index: Some(4),
                category: Some("High".to_string()),
                in_season: true,
            }],
            updated_at: 0.0,
        };
        let mut day = inputs(9, 0.0);
        day.pollen = Some(&pollen);
        let alerts = evaluate(&config, &day, &none);
        assert_eq!(alerts[0].key, "pollen-2026-04-03");
        assert_eq!(alerts[0].body, "Tree pollen is high. Mostly Oak.");
        let mut night = inputs(2, 0.0);
        night.pollen = Some(&pollen);
        assert!(evaluate(&config, &night, &none).is_empty());
    }
}
