//! The house: Qingping monitors on the shared MQTT broker, and the zones of a
//! second Kumo site on the office account.
//!
//! Each zone can be paired with one monitor. A paired zone with automation
//! switched on runs the office's temperature band against the monitor's
//! reading, not against the indoor unit's coarse whole-degree sensor: heat
//! starts at or below `heat_on`, the unit is switched off at `heat_off`, and
//! likewise for cooling when cooling is enabled for the zone.
//!
//! A change made by hand -- from the Home tab, or from the Kumo app, detected
//! as a mode the server did not set -- holds that zone for
//! `home.manual_hold_minutes` before automation touches it again.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, RwLock},
    time::Duration,
};

use anyhow::{Result, anyhow, bail};
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{sync::Mutex as AsyncMutex, task::JoinHandle, time};

use crate::{
    config::{AppConfig, HomeConfig, MitsubishiConfig},
    db::{self, HomeActionRow, HomeSensorRow},
    hvac::{
        HvacControlMode, HvacModeCommand, parse_kumo_adapter_status, read_kumo_site_zones,
        send_kumo_zone_command,
    },
    philips::{LockStatus, PhilipsClient},
    qingping::{QingpingReading, normalize_device_mac, payload_battery, payload_sample_timestamp},
};

pub const HOME_SETTINGS_KEY: &str = "home_settings";
/// After the server commands a zone, Kumo can take a while to report the new
/// mode. A different mode seen within this window is not treated as a change
/// made by hand.
const COMMAND_SETTLE_SECONDS: f64 = 5.0 * 60.0;
const RECENT_ACTION_LIMIT: usize = 30;
const MIN_TARGET_TEMP_F: i64 = 55;
const MAX_TARGET_TEMP_F: i64 = 85;
const DEFAULT_TARGET_TEMP_F: i64 = 68;
/// A room set to heat starts this far below its set temperature and stops
/// this far above it (the other way round for cool).
const BAND_HALF_WIDTH_F: f64 = 1.5;
/// Half the gap between the heat and cool setpoints when a room without a
/// monitor runs the unit's own auto mode: 1 C either side of the set
/// temperature, so the unit has a 2 C deadband to rest in.
const THERMOSTAT_AUTO_HALF_GAP_C: f64 = 1.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HomeSensorReading {
    pub temp_c: Option<f64>,
    pub humidity: Option<f64>,
    pub co2_ppm: Option<i64>,
    pub pm25: Option<i64>,
    pub pm10: Option<i64>,
    pub battery: Option<i64>,
    /// Unix seconds the sample was measured (its arrival time if the payload
    /// does not say).
    pub received_at: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HomeZone {
    pub serial: String,
    pub name: String,
    pub connected: bool,
    pub power: bool,
    /// off, heat, cool, auto, dry or vent.
    pub mode: String,
    /// The indoor unit's own reading, whole degrees C.
    pub room_temp_c: Option<f64>,
    pub heat_setpoint_c: Option<f64>,
    pub cool_setpoint_c: Option<f64>,
}

/// What a room is set to. With a paired monitor, OA keeps the room at
/// `target_temp_f` by switching the unit on and off around it; Auto picks
/// heat or cool from the reading. Without one, the unit's own thermostat
/// holds the set temperature.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZoneMode {
    #[default]
    Off,
    Auto,
    Heat,
    Cool,
}

impl ZoneMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "auto" => Some(Self::Auto),
            "heat" => Some(Self::Heat),
            "cool" => Some(Self::Cool),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeZoneSettings {
    pub sensor_mac: Option<String>,
    pub mode: ZoneMode,
    /// The set temperature. The unit runs until the monitor reads
    /// `band_half_width_f` past it, and starts again `band_half_width_f`
    /// short of it.
    pub target_temp_f: i64,
    // Settings saved before set temperatures. Read once by `migrate`, never
    // written back.
    #[serde(rename = "automation_enabled", skip_serializing)]
    legacy_automation_enabled: Option<bool>,
    #[serde(rename = "heat_on_temp_f", skip_serializing)]
    legacy_heat_on_temp_f: Option<i64>,
    #[serde(rename = "heat_off_temp_f", skip_serializing)]
    legacy_heat_off_temp_f: Option<i64>,
}

impl Default for HomeZoneSettings {
    fn default() -> Self {
        Self {
            sensor_mac: None,
            mode: ZoneMode::Off,
            target_temp_f: DEFAULT_TARGET_TEMP_F,
            legacy_automation_enabled: None,
            legacy_heat_on_temp_f: None,
            legacy_heat_off_temp_f: None,
        }
    }
}

impl HomeZoneSettings {
    pub fn validate(&self) -> Result<()> {
        if !(MIN_TARGET_TEMP_F..=MAX_TARGET_TEMP_F).contains(&self.target_temp_f) {
            bail!("set temperature must be between {MIN_TARGET_TEMP_F} and {MAX_TARGET_TEMP_F} F");
        }
        Ok(())
    }

    /// Turns a heat band saved before set temperatures into one: automation
    /// on becomes Heat, and the set temperature is the band's middle.
    fn migrate(&mut self) {
        if let (Some(on), Some(off)) = (
            self.legacy_heat_on_temp_f.take(),
            self.legacy_heat_off_temp_f.take(),
        ) {
            self.target_temp_f = ((on + off) as f64 / 2.0)
                .round()
                .clamp(MIN_TARGET_TEMP_F as f64, MAX_TARGET_TEMP_F as f64)
                as i64;
        }
        if self.legacy_automation_enabled.take() == Some(true) && self.mode == ZoneMode::Off {
            self.mode = ZoneMode::Heat;
        }
    }
}

/// Partial update from the app. `sensor_mac: ""` unpairs the zone.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct HomeZoneSettingsUpdate {
    pub sensor_mac: Option<String>,
    pub mode: Option<String>,
    pub target_temp_f: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeSettings {
    /// Keyed by Kumo device serial.
    pub zones: BTreeMap<String, HomeZoneSettings>,
    /// Keyed by normalized MAC.
    pub sensor_names: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ZoneRuntime {
    /// The mode the server last set or accepted; a different reported mode
    /// outside the settle window means someone changed it by hand.
    pub expected_mode: Option<String>,
    pub last_command_at: Option<f64>,
    pub manual_hold_until: Option<f64>,
    /// The room setting (mode and set temperature) last handed to the unit's
    /// own thermostat, for rooms without a monitor. A setpoint the unit
    /// reports differently afterwards was changed in the Kumo app and is left
    /// alone until the room setting changes.
    pub applied_setting: Option<(ZoneMode, i64)>,
    /// Why automation did or did not act on the last evaluation.
    pub status: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ZoneDecision {
    Idle(String),
    Command {
        command: HvacModeCommand,
        action: &'static str,
        temp_f: f64,
    },
}

#[derive(Debug, Default)]
struct HomeInner {
    sensors: HashMap<String, HomeSensorReading>,
    last_stored_at: HashMap<String, f64>,
    zones: Vec<HomeZone>,
    zones_updated_at: Option<f64>,
    kumo_error: Option<String>,
    settings: HomeSettings,
    runtime: HashMap<String, ZoneRuntime>,
    lock: Option<LockStatus>,
    lock_updated_at: Option<f64>,
    lock_error: Option<String>,
    last_lock_command_at: Option<f64>,
}

#[derive(Clone)]
pub struct HomeState {
    inner: Arc<RwLock<HomeInner>>,
    config: Arc<HomeConfig>,
    mitsubishi: Arc<MitsubishiConfig>,
    database_path: PathBuf,
    /// Serializes zone writes so automation and a manual command never race.
    command_lock: Arc<AsyncMutex<()>>,
    /// The front door lock, when `philips_home_access` is configured.
    door_lock: Option<Arc<PhilipsClient>>,
    /// Serializes lock commands.
    door_lock_commands: Arc<AsyncMutex<()>>,
}

/// The front door lock as the Home tab shows it.
#[derive(Debug, Clone, Serialize)]
pub struct HomeLockView {
    #[serde(flatten)]
    pub status: Option<LockStatus>,
    pub updated_at: Option<f64>,
    pub error: Option<String>,
    pub allow_unlock: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HomeSnapshot {
    pub enabled: bool,
    pub active_control_enabled: bool,
    pub zones: Vec<HomeZoneView>,
    pub sensors: Vec<HomeSensorView>,
    pub zones_updated_at: Option<f64>,
    pub kumo_error: Option<String>,
    pub sensor_stale_seconds: u64,
    pub recent_actions: Vec<HomeActionRow>,
    pub default_zone_settings: HomeZoneSettings,
    /// The unit starts this far short of the set temperature and stops this
    /// far past it.
    pub band_half_width_f: f64,
    pub min_target_temp_f: i64,
    pub max_target_temp_f: i64,
    /// Absent when no lock is configured.
    pub lock: Option<HomeLockView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HomeZoneView {
    #[serde(flatten)]
    pub zone: HomeZone,
    pub settings: HomeZoneSettings,
    pub sensor: Option<HomeSensorView>,
    pub manual_hold_until: Option<f64>,
    pub automation_status: Option<String>,
    /// heating, cooling, idle (set to heat or cool, unit resting) or off.
    pub activity: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct HomeSensorView {
    pub mac: String,
    pub name: String,
    pub reading: Option<HomeSensorReading>,
    pub stale: bool,
    pub zone_serial: Option<String>,
}

impl HomeState {
    pub fn new(config: &AppConfig) -> Self {
        let mut settings =
            match db::get_setting::<HomeSettings>(&config.runtime.database_path, HOME_SETTINGS_KEY)
            {
                Ok(settings) => settings.unwrap_or_default(),
                Err(error) => {
                    tracing::warn!("ignoring unreadable home settings: {error:#}");
                    HomeSettings::default()
                }
            };
        for zone in settings.zones.values_mut() {
            zone.migrate();
        }
        Self {
            inner: Arc::new(RwLock::new(HomeInner {
                settings,
                ..HomeInner::default()
            })),
            config: Arc::new(config.home.clone()),
            mitsubishi: Arc::new(config.mitsubishi.clone()),
            database_path: config.runtime.database_path.clone(),
            command_lock: Arc::new(AsyncMutex::new(())),
            door_lock: door_lock_client(&config.home),
            door_lock_commands: Arc::new(AsyncMutex::new(())),
        }
    }

    pub fn enabled(&self) -> bool {
        self.config.enabled
    }

    /// Normalized MACs of the configured home monitors.
    pub fn sensor_macs(&self) -> Vec<String> {
        home_sensor_macs(&self.config)
    }

    pub fn is_home_sensor(&self, mac: &str) -> bool {
        let mac = normalize_device_mac(mac);
        self.sensor_macs().contains(&mac)
    }

    /// Records a parsed reading from a home monitor. Called from the MQTT
    /// ingest thread, so it does no async work.
    pub fn apply_reading(&self, reading: &QingpingReading) {
        let now = unix_now();
        let mac = normalize_device_mac(&reading.mac_hint);
        // A batch upload's sample can be many minutes old; staleness is
        // judged from when it was measured, not when it arrived.
        let sampled_at = payload_sample_timestamp(&reading.raw_data)
            .map(|timestamp| (timestamp as f64).min(now))
            .unwrap_or(now);
        if self
            .read()
            .sensors
            .get(&mac)
            // The same sample can arrive twice, in a realtime upload and a
            // batch; only a newer one replaces the current reading.
            .is_some_and(|current| current.received_at >= sampled_at)
        {
            return;
        }
        let sensor = HomeSensorReading {
            temp_c: reading.temp_c,
            humidity: reading.humidity,
            co2_ppm: reading.co2_ppm,
            pm25: reading.pm25,
            pm10: reading.pm10,
            battery: payload_battery(&reading.raw_data),
            received_at: sampled_at,
        };
        let store = {
            let mut inner = self.write();
            inner.sensors.insert(mac.clone(), sensor.clone());
            let due = inner
                .last_stored_at
                .get(&mac)
                .is_none_or(|last| now - last >= self.config.sensor_store_interval_seconds as f64);
            if due {
                inner.last_stored_at.insert(mac.clone(), now);
            }
            due
        };
        if store {
            let row = HomeSensorRow {
                mac,
                temp_c: sensor.temp_c,
                humidity: sensor.humidity,
                co2_ppm: sensor.co2_ppm,
                pm25: sensor.pm25,
                pm10: sensor.pm10,
                battery: sensor.battery,
                sampled_at,
            };
            if let Err(error) = db::insert_home_sensor_reading(&self.database_path, &row) {
                tracing::warn!("failed to store home sensor reading: {error:#}");
            }
        }
    }

    pub fn snapshot(&self) -> HomeSnapshot {
        let now = unix_now();
        let recent_actions = db::recent_home_actions(&self.database_path, RECENT_ACTION_LIMIT)
            .unwrap_or_else(|error| {
                tracing::warn!("failed to read home actions: {error:#}");
                Vec::new()
            });
        let inner = self.read();
        let paired: HashMap<String, String> = inner
            .settings
            .zones
            .iter()
            .filter_map(|(serial, settings)| {
                settings
                    .sensor_mac
                    .as_ref()
                    .map(|mac| (mac.clone(), serial.clone()))
            })
            .collect();
        let sensors: Vec<HomeSensorView> = self
            .sensor_macs()
            .into_iter()
            .map(|mac| self.sensor_view(&inner, &mac, paired.get(&mac).cloned(), now))
            .collect();
        let zones = order_zones(&inner.zones, &self.config.zone_order)
            .into_iter()
            .map(|zone| {
                let settings = inner
                    .settings
                    .zones
                    .get(&zone.serial)
                    .cloned()
                    .unwrap_or_default();
                let sensor = settings
                    .sensor_mac
                    .as_ref()
                    .map(|mac| self.sensor_view(&inner, mac, Some(zone.serial.clone()), now));
                let runtime = inner.runtime.get(&zone.serial);
                HomeZoneView {
                    zone: zone.clone(),
                    sensor,
                    manual_hold_until: runtime
                        .and_then(|runtime| runtime.manual_hold_until)
                        .filter(|until| *until > now),
                    automation_status: runtime.and_then(|runtime| runtime.status.clone()),
                    activity: zone_activity(zone, &settings),
                    settings,
                }
            })
            .collect();

        HomeSnapshot {
            enabled: self.config.enabled,
            active_control_enabled: self.config.active_control_enabled,
            zones,
            sensors,
            zones_updated_at: inner.zones_updated_at,
            kumo_error: inner.kumo_error.clone(),
            sensor_stale_seconds: self.config.sensor_stale_seconds,
            recent_actions,
            default_zone_settings: HomeZoneSettings::default(),
            band_half_width_f: BAND_HALF_WIDTH_F,
            min_target_temp_f: MIN_TARGET_TEMP_F,
            max_target_temp_f: MAX_TARGET_TEMP_F,
            lock: self.door_lock.as_ref().map(|_| HomeLockView {
                status: inner.lock.clone(),
                updated_at: inner.lock_updated_at,
                error: inner.lock_error.clone(),
                allow_unlock: self.config.lock.allow_unlock,
            }),
        }
    }

    pub fn has_door_lock(&self) -> bool {
        self.door_lock.is_some()
    }

    /// Reads the lock's state from the Philips cloud.
    pub async fn refresh_door_lock(&self) {
        let Some(client) = self.door_lock.clone() else {
            return;
        };
        let result = client.lock_status().await;
        let mut inner = self.write();
        match result {
            Ok(status) => {
                inner.lock = Some(status);
                inner.lock_updated_at = Some(unix_now());
                inner.lock_error = None;
            }
            Err(error) => {
                tracing::warn!("front door lock poll failed: {error:#}");
                inner.lock_error = Some(format!("{error:#}"));
            }
        }
    }

    /// Locks or unlocks the front door from the Home tab. Never called by
    /// automation.
    pub async fn command_door_lock(&self, locked: bool, requested_by: &str) -> Result<()> {
        let client = self
            .door_lock
            .clone()
            .ok_or_else(|| anyhow!("no front door lock is configured"))?;
        if !locked && !self.config.lock.allow_unlock {
            bail!("unlocking from OA is turned off");
        }
        let _guard = self.door_lock_commands.lock().await;
        let now = unix_now();
        let status = {
            let inner = self.read();
            if inner
                .last_lock_command_at
                .is_some_and(|at| now - at < LOCK_COMMAND_INTERVAL_SECONDS)
            {
                bail!("wait a few seconds between lock commands");
            }
            inner.lock.clone()
        };
        let status = match status {
            Some(status) => status,
            None => client.lock_status().await?,
        };
        if status.gateway {
            bail!("this lock is behind a Philips gateway, which OA does not drive");
        }
        let action = if locked { "lock" } else { "unlock" };
        self.write().last_lock_command_at = Some(now);
        let result = client.set_locked(&status.esn, locked).await;
        let reason = format!("Home tab ({requested_by})");
        let row = HomeActionRow {
            timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            zone_serial: LOCK_ACTION_ID.to_string(),
            zone_name: Some(status.name.clone()),
            action: if result.is_ok() {
                action.to_string()
            } else {
                format!("{action} failed")
            },
            setpoint_c: None,
            temp_c: None,
            source: "manual".to_string(),
            reason: Some(reason),
        };
        if let Err(error) = db::insert_home_action(&self.database_path, &row) {
            tracing::warn!("failed to log front door lock command: {error:#}");
        }
        result?;
        tracing::info!("front door {action} sent by {requested_by}");
        {
            let mut inner = self.write();
            if let Some(current) = inner.lock.as_mut() {
                current.locked = Some(locked);
                current.state_changed_at = Some(now as i64);
            }
        }
        // The cloud learns the new state from the lock a few seconds later.
        let home = self.clone();
        tokio::spawn(async move {
            time::sleep(Duration::from_secs(LOCK_CONFIRM_DELAY_SECONDS)).await;
            home.refresh_door_lock().await;
        });
        Ok(())
    }

    fn sensor_view(
        &self,
        inner: &HomeInner,
        mac: &str,
        zone_serial: Option<String>,
        now: f64,
    ) -> HomeSensorView {
        let reading = inner.sensors.get(mac).cloned();
        let stale = reading.as_ref().is_none_or(|reading| {
            now - reading.received_at > self.config.sensor_stale_seconds as f64
        });
        HomeSensorView {
            mac: mac.to_string(),
            name: inner
                .settings
                .sensor_names
                .get(mac)
                .cloned()
                .or_else(|| self.configured_sensor_name(mac))
                .unwrap_or_else(|| format!("Qingping {}", mac_suffix(mac))),
            reading,
            stale,
            zone_serial,
        }
    }

    fn configured_sensor_name(&self, mac: &str) -> Option<String> {
        self.config
            .sensors
            .iter()
            .find(|sensor| normalize_device_mac(&sensor.mac) == mac)
            .and_then(|sensor| sensor.name.clone())
            .filter(|name| !name.trim().is_empty())
    }

    /// Reads the home site's zones and notices modes changed outside OA.
    pub async fn refresh_zones(&self) -> Result<()> {
        let result = read_kumo_site_zones(&self.mitsubishi, &self.config.kumo_site_name).await;
        let raw_zones = match result {
            Ok(raw_zones) => raw_zones,
            Err(error) => {
                self.write().kumo_error = Some(format!("{error:#}"));
                return Err(error);
            }
        };
        let zones: Vec<HomeZone> = raw_zones.iter().filter_map(parse_home_zone).collect();
        let now = unix_now();
        let hold_seconds = self.manual_hold_seconds();
        let mut external_changes = Vec::new();
        {
            let mut inner = self.write();
            for zone in &zones {
                let runtime = inner.runtime.entry(zone.serial.clone()).or_default();
                if note_reported_mode(runtime, &zone.mode, now, hold_seconds) {
                    external_changes.push(zone.clone());
                }
            }
            inner.zones = zones;
            inner.zones_updated_at = Some(now);
            inner.kumo_error = None;
        }
        for zone in external_changes {
            tracing::info!(
                "home zone {} changed to {} outside OA; holding automation",
                zone.name,
                zone.mode
            );
            self.log_action(&zone, &zone.mode, None, None, "kumo", "changed outside OA");
        }
        Ok(())
    }

    /// One automation pass over every zone.
    /// The zone's decision from its current settings, reading and runtime.
    fn decide_zone_now(
        &self,
        serial: &str,
        now: f64,
    ) -> Option<(HomeZone, HomeZoneSettings, ZoneDecision)> {
        let inner = self.read();
        let zone = inner.zones.iter().find(|zone| zone.serial == serial)?;
        let settings = inner
            .settings
            .zones
            .get(serial)
            .cloned()
            .unwrap_or_default();
        let sensor = settings
            .sensor_mac
            .as_ref()
            .and_then(|mac| inner.sensors.get(mac));
        let runtime = inner.runtime.get(serial).cloned().unwrap_or_default();
        let decision = decide_zone(zone, &settings, sensor, &runtime, &self.config, now);
        Some((zone.clone(), settings, decision))
    }

    pub async fn run_automation(&self) {
        let _guard = self.command_lock.lock().await;
        let serials: Vec<String> = self
            .read()
            .zones
            .iter()
            .map(|zone| zone.serial.clone())
            .collect();

        for serial in serials {
            // Decide each zone just before acting on it: a settings change
            // made while an earlier zone's write was in flight must count.
            self.run_zone(&serial, "automation").await;
        }
    }

    /// Acts on a room's new mode or set temperature straight away rather than
    /// at the next poll. A change from the app is the household's decision,
    /// so it ends any Kumo-app hold and skips the wait between automated
    /// writes.
    pub async fn apply_zone_now(&self, serial: &str) -> Result<()> {
        let _guard = self.command_lock.lock().await;
        let zone = self
            .zone(serial)
            .ok_or_else(|| anyhow!("unknown home zone {serial}"))?;
        let mode = {
            let mut inner = self.write();
            let runtime = inner.runtime.entry(serial.to_string()).or_default();
            runtime.manual_hold_until = None;
            runtime.last_command_at = None;
            inner
                .settings
                .zones
                .get(serial)
                .map(|settings| settings.mode)
                .unwrap_or_default()
        };
        if mode != ZoneMode::Off {
            self.run_zone(serial, "app").await;
            return Ok(());
        }
        if zone.mode != "off" {
            self.send(&zone, HvacModeCommand::new(HvacControlMode::Off, None))
                .await?;
            self.mark_commanded(serial, HvacControlMode::Off, unix_now(), None);
            self.log_action(&zone, "off", None, None, "app", "set to off");
        }
        self.set_status(serial, "off".to_string());
        Ok(())
    }

    /// One zone's decision, acted on. Callers hold `command_lock`.
    async fn run_zone(&self, serial: &str, source: &str) {
        let now = unix_now();
        let Some((zone, settings, decision)) = self.decide_zone_now(serial, now) else {
            return;
        };
        match decision {
            ZoneDecision::Idle(status) => self.set_status(&zone.serial, status),
            ZoneDecision::Command {
                command,
                action,
                temp_f,
            } => {
                if !self.config.active_control_enabled {
                    self.set_status(
                        &zone.serial,
                        format!("would {action} at {temp_f:.1}F (home control is off)"),
                    );
                    return;
                }
                let reason = format!("{action} at {temp_f:.1}F");
                match self.send(&zone, command).await {
                    Ok(()) => {
                        self.mark_commanded(&zone.serial, command.mode, now, None);
                        self.write()
                            .runtime
                            .entry(zone.serial.clone())
                            .or_default()
                            .applied_setting = Some((settings.mode, settings.target_temp_f));
                        self.set_status(&zone.serial, reason.clone());
                        self.log_action(
                            &zone,
                            command.mode.as_str(),
                            command_setpoint(command),
                            Some(fahrenheit_to_celsius(temp_f)),
                            source,
                            &reason,
                        );
                    }
                    Err(error) => {
                        tracing::warn!("home zone {} write failed: {error:#}", zone.name);
                        self.set_status(&zone.serial, format!("{action} failed: {error}"));
                    }
                }
            }
        }
    }

    /// A mode change asked for from the Home tab. Holds automation for the
    /// zone so the next pass does not undo it.
    pub async fn command_zone(
        &self,
        serial: &str,
        mode: HvacControlMode,
        setpoint_c: Option<f64>,
    ) -> Result<()> {
        let _guard = self.command_lock.lock().await;
        let zone = self
            .zone(serial)
            .ok_or_else(|| anyhow!("unknown home zone {serial}"))?;
        let setpoint_c = setpoint_c.map(round_half_degree);
        if let Some(setpoint_c) = setpoint_c
            && !(10.0..=31.0).contains(&setpoint_c)
        {
            bail!("setpoint {setpoint_c} C is out of range");
        }
        let command = match mode {
            HvacControlMode::Off => HvacModeCommand::new(HvacControlMode::Off, None),
            HvacControlMode::Heat => HvacModeCommand::new(
                HvacControlMode::Heat,
                Some(setpoint_c.or(zone.heat_setpoint_c).unwrap_or(21.0)),
            ),
            HvacControlMode::Cool => HvacModeCommand::new(
                HvacControlMode::Cool,
                Some(setpoint_c.or(zone.cool_setpoint_c).unwrap_or(24.0)),
            ),
            HvacControlMode::Auto => HvacModeCommand::auto(
                zone.heat_setpoint_c.unwrap_or(20.0),
                zone.cool_setpoint_c.unwrap_or(25.0),
            ),
        };
        self.send(&zone, command).await?;
        let now = unix_now();
        self.mark_commanded(serial, mode, now, Some(now + self.manual_hold_seconds()));
        self.set_status(serial, "manual change from the Home tab".to_string());
        self.log_action(
            &zone,
            mode.as_str(),
            command_setpoint(command),
            None,
            "manual",
            "Home tab",
        );
        Ok(())
    }

    pub fn resume_automation(&self, serial: &str) -> Result<()> {
        if self.zone(serial).is_none() {
            bail!("unknown home zone {serial}");
        }
        let mut inner = self.write();
        let runtime = inner.runtime.entry(serial.to_string()).or_default();
        runtime.manual_hold_until = None;
        Ok(())
    }

    pub fn update_zone_settings(
        &self,
        serial: &str,
        update: HomeZoneSettingsUpdate,
    ) -> Result<HomeZoneSettings> {
        if self.zone(serial).is_none() {
            bail!("unknown home zone {serial}");
        }
        let sensor_mac = match update.sensor_mac.as_deref().map(str::trim) {
            None => None,
            Some("") => Some(None),
            Some(mac) => {
                let mac = normalize_device_mac(mac);
                if !self.sensor_macs().contains(&mac) {
                    bail!("unknown home sensor {mac}");
                }
                Some(Some(mac))
            }
        };

        let mut inner = self.write();
        let mut settings = inner
            .settings
            .zones
            .get(serial)
            .cloned()
            .unwrap_or_default();
        if let Some(sensor_mac) = sensor_mac {
            settings.sensor_mac = sensor_mac;
        }
        if let Some(mode) = update.mode.as_deref() {
            settings.mode = ZoneMode::parse(mode)
                .ok_or_else(|| anyhow!("mode must be off, auto, heat or cool"))?;
        }
        if let Some(value) = update.target_temp_f {
            settings.target_temp_f = value;
        }
        settings.validate()?;

        let mut next = inner.settings.clone();
        if let Some(mac) = settings.sensor_mac.clone() {
            // A monitor drives one zone at most.
            for (other_serial, other) in next.zones.iter_mut() {
                if other_serial != serial && other.sensor_mac.as_deref() == Some(mac.as_str()) {
                    other.sensor_mac = None;
                }
            }
        }
        next.zones.insert(serial.to_string(), settings.clone());
        db::set_setting(&self.database_path, HOME_SETTINGS_KEY, &next)?;
        inner.settings = next;
        Ok(settings)
    }

    pub fn rename_sensor(&self, mac: &str, name: &str) -> Result<()> {
        let mac = normalize_device_mac(mac);
        if !self.sensor_macs().contains(&mac) {
            bail!("unknown home sensor {mac}");
        }
        let name = name.trim();
        if name.chars().count() > 40 {
            bail!("sensor name is longer than 40 characters");
        }
        let mut inner = self.write();
        let mut next = inner.settings.clone();
        if name.is_empty() {
            next.sensor_names.remove(&mac);
        } else {
            next.sensor_names.insert(mac, name.to_string());
        }
        db::set_setting(&self.database_path, HOME_SETTINGS_KEY, &next)?;
        inner.settings = next;
        Ok(())
    }

    async fn send(&self, zone: &HomeZone, command: HvacModeCommand) -> Result<()> {
        send_kumo_zone_command(&self.mitsubishi, &zone.serial, command).await?;
        let mut inner = self.write();
        if let Some(cached) = inner
            .zones
            .iter_mut()
            .find(|cached| cached.serial == zone.serial)
        {
            cached.mode = command.mode.as_str().to_string();
            cached.power = command.mode != HvacControlMode::Off;
            match command.mode {
                HvacControlMode::Heat => cached.heat_setpoint_c = command.setpoint_c,
                HvacControlMode::Cool => cached.cool_setpoint_c = command.setpoint_c,
                HvacControlMode::Auto => {
                    cached.heat_setpoint_c = command.heat_setpoint_c;
                    cached.cool_setpoint_c = command.cool_setpoint_c;
                }
                HvacControlMode::Off => {}
            }
        }
        Ok(())
    }

    fn mark_commanded(
        &self,
        serial: &str,
        mode: HvacControlMode,
        now: f64,
        hold_until: Option<f64>,
    ) {
        let mut inner = self.write();
        let runtime = inner.runtime.entry(serial.to_string()).or_default();
        runtime.expected_mode = Some(mode.as_str().to_string());
        runtime.last_command_at = Some(now);
        if hold_until.is_some() {
            runtime.manual_hold_until = hold_until;
        }
    }

    fn set_status(&self, serial: &str, status: String) {
        let mut inner = self.write();
        inner.runtime.entry(serial.to_string()).or_default().status = Some(status);
    }

    fn log_action(
        &self,
        zone: &HomeZone,
        action: &str,
        setpoint_c: Option<f64>,
        temp_c: Option<f64>,
        source: &str,
        reason: &str,
    ) {
        let row = HomeActionRow {
            timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            zone_serial: zone.serial.clone(),
            zone_name: Some(zone.name.clone()),
            action: action.to_string(),
            setpoint_c,
            temp_c,
            source: source.to_string(),
            reason: Some(reason.to_string()),
        };
        if let Err(error) = db::insert_home_action(&self.database_path, &row) {
            tracing::warn!("failed to log home action: {error:#}");
        }
    }

    fn zone(&self, serial: &str) -> Option<HomeZone> {
        self.read()
            .zones
            .iter()
            .find(|zone| zone.serial == serial)
            .cloned()
    }

    fn manual_hold_seconds(&self) -> f64 {
        self.config.manual_hold_minutes as f64 * 60.0
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, HomeInner> {
        self.inner
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, HomeInner> {
        self.inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

const LOCK_ACTION_ID: &str = "front-door-lock";
const LOCK_COMMAND_INTERVAL_SECONDS: f64 = 5.0;
const LOCK_CONFIRM_DELAY_SECONDS: u64 = 15;

fn door_lock_client(config: &HomeConfig) -> Option<Arc<PhilipsClient>> {
    if !config.enabled || !config.lock.is_configured() {
        return None;
    }
    match PhilipsClient::new(&config.lock) {
        Ok(client) => Some(Arc::new(client)),
        Err(error) => {
            tracing::warn!("front door lock disabled: {error:#}");
            None
        }
    }
}

/// Polls the front door lock's state.
pub fn start_door_lock_poll(home: HomeState) -> Option<JoinHandle<()>> {
    if !home.has_door_lock() {
        return None;
    }
    let interval_seconds = home.config.lock.poll_interval_seconds.max(30);
    Some(tokio::spawn(async move {
        let mut interval = time::interval(Duration::from_secs(interval_seconds));
        interval.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            home.refresh_door_lock().await;
        }
    }))
}

pub fn home_sensor_macs(config: &HomeConfig) -> Vec<String> {
    if !config.enabled {
        return Vec::new();
    }
    let mut macs: Vec<String> = config
        .sensors
        .iter()
        .map(|sensor| normalize_device_mac(&sensor.mac))
        .filter(|mac| !mac.is_empty())
        .collect();
    macs.sort();
    macs.dedup();
    macs
}

/// Polls the home zones and runs automation after each read.
pub fn start_home_poll(home: HomeState) -> Option<JoinHandle<()>> {
    if !home.enabled() {
        tracing::info!("home automation disabled");
        return None;
    }
    let interval_seconds = home.config.poll_interval_seconds.max(30);
    Some(tokio::spawn(async move {
        let mut interval = time::interval(Duration::from_secs(interval_seconds));
        loop {
            interval.tick().await;
            match home.refresh_zones().await {
                Ok(()) => home.run_automation().await,
                Err(error) => tracing::warn!("home zone poll failed: {error:#}"),
            }
        }
    }))
}

/// Updates the zone's expected mode from a fresh report. Returns true when
/// the mode was changed outside OA, which starts a manual hold.
fn note_reported_mode(
    runtime: &mut ZoneRuntime,
    reported_mode: &str,
    now: f64,
    hold_seconds: f64,
) -> bool {
    match runtime.expected_mode.as_deref() {
        None => {
            runtime.expected_mode = Some(reported_mode.to_string());
            false
        }
        Some(expected) if expected == reported_mode => false,
        Some(_) => {
            let settling = runtime
                .last_command_at
                .is_some_and(|at| now - at < COMMAND_SETTLE_SECONDS);
            if settling {
                return false;
            }
            runtime.expected_mode = Some(reported_mode.to_string());
            runtime.manual_hold_until = Some(now + hold_seconds);
            true
        }
    }
}

/// Zones in `zone_order` (names, case-insensitive) first, in that order; the
/// rest after them in Kumo's order.
fn order_zones<'a>(zones: &'a [HomeZone], zone_order: &[String]) -> Vec<&'a HomeZone> {
    let rank = |zone: &HomeZone| {
        zone_order
            .iter()
            .position(|name| name.trim().eq_ignore_ascii_case(zone.name.trim()))
            .unwrap_or(usize::MAX)
    };
    let mut ordered: Vec<&HomeZone> = zones.iter().collect();
    ordered.sort_by_key(|zone| rank(zone));
    ordered
}

fn zone_activity(zone: &HomeZone, settings: &HomeZoneSettings) -> &'static str {
    match zone.mode.as_str() {
        "heat" => "heating",
        "cool" => "cooling",
        _ if settings.mode != ZoneMode::Off => "idle",
        _ => "off",
    }
}

/// Hysteresis around the room's set temperature, from its paired monitor.
pub fn decide_zone(
    zone: &HomeZone,
    settings: &HomeZoneSettings,
    sensor: Option<&HomeSensorReading>,
    runtime: &ZoneRuntime,
    config: &HomeConfig,
    now: f64,
) -> ZoneDecision {
    let idle = |reason: &str| ZoneDecision::Idle(reason.to_string());
    if settings.mode == ZoneMode::Off {
        return idle("off");
    }
    if settings.sensor_mac.is_none() {
        return decide_thermostat_zone(zone, settings, runtime, config, now);
    }
    let Some(sensor) = sensor else {
        return idle("waiting for the monitor");
    };
    if now - sensor.received_at > config.sensor_stale_seconds as f64 {
        return idle("monitor is offline");
    }
    let Some(temp_c) = sensor.temp_c else {
        return idle("monitor has no temperature");
    };
    if !zone.connected {
        return idle("indoor unit is offline");
    }
    if runtime.manual_hold_until.is_some_and(|until| until > now) {
        return idle("holding after a change in the Kumo app");
    }
    if runtime
        .last_command_at
        .is_some_and(|at| now - at < config.min_action_interval_seconds as f64)
    {
        return idle("waiting after the last change");
    }

    let temp_f = celsius_to_fahrenheit(temp_c);
    let target_f = settings.target_temp_f as f64;
    let width_f = BAND_HALF_WIDTH_F;
    let stop = |action: &'static str| ZoneDecision::Command {
        command: HvacModeCommand::new(HvacControlMode::Off, None),
        action,
        temp_f,
    };
    match settings.mode {
        ZoneMode::Off => idle("off"),
        // Heat below the band and cool above it, each stopping at the set
        // temperature: the 1.5F either side where nothing runs keeps the
        // unit from swinging between heat and cool.
        ZoneMode::Auto => match zone.mode.as_str() {
            "heat" if temp_f >= target_f => stop("pause heat"),
            "heat" => idle("heating"),
            "cool" if temp_f <= target_f => stop("pause cool"),
            "cool" => idle("cooling"),
            _ if temp_f <= target_f - width_f => ZoneDecision::Command {
                command: HvacModeCommand::new(
                    HvacControlMode::Heat,
                    Some(heat_start_setpoint_c(zone, target_f)),
                ),
                action: "start heat",
                temp_f,
            },
            _ if temp_f >= target_f + width_f => ZoneDecision::Command {
                command: HvacModeCommand::new(
                    HvacControlMode::Cool,
                    Some(cool_start_setpoint_c(zone, target_f)),
                ),
                action: "start cool",
                temp_f,
            },
            "off" => idle("in band"),
            _ => stop("stop the unit"),
        },
        ZoneMode::Heat => {
            let start = ZoneDecision::Command {
                command: HvacModeCommand::new(
                    HvacControlMode::Heat,
                    Some(heat_start_setpoint_c(zone, target_f + width_f)),
                ),
                action: "start heat",
                temp_f,
            };
            match zone.mode.as_str() {
                "heat" if temp_f >= target_f + width_f => stop("pause heat"),
                "heat" => idle("heating"),
                _ if temp_f <= target_f - width_f => start,
                "off" => idle("in band"),
                // Cool, auto, dry or fan while the room is set to heat, and
                // no Kumo-app hold is left: the room's setting wins.
                _ => stop("stop the unit"),
            }
        }
        ZoneMode::Cool => {
            let start = ZoneDecision::Command {
                command: HvacModeCommand::new(
                    HvacControlMode::Cool,
                    Some(cool_start_setpoint_c(zone, target_f - width_f)),
                ),
                action: "start cool",
                temp_f,
            };
            match zone.mode.as_str() {
                "cool" if temp_f <= target_f - width_f => stop("stop cool"),
                "cool" => idle("cooling"),
                _ if temp_f >= target_f + width_f => start,
                "off" => idle("in band"),
                _ => stop("stop the unit"),
            }
        }
    }
}

/// A room without a monitor: its set temperature goes to the unit's own
/// thermostat, and OA only keeps the unit in the room's mode. Auto uses the
/// unit's dual-setpoint auto around the set temperature.
fn decide_thermostat_zone(
    zone: &HomeZone,
    settings: &HomeZoneSettings,
    runtime: &ZoneRuntime,
    config: &HomeConfig,
    now: f64,
) -> ZoneDecision {
    let idle = |reason: &str| ZoneDecision::Idle(reason.to_string());
    if !zone.connected {
        return idle("indoor unit is offline");
    }
    if runtime.manual_hold_until.is_some_and(|until| until > now) {
        return idle("holding after a change in the Kumo app");
    }
    let target_f = settings.target_temp_f;
    let target_c = round_half_degree(fahrenheit_to_celsius(target_f as f64));
    let (command, wanted_mode) = match settings.mode {
        ZoneMode::Off => return idle("off"),
        ZoneMode::Heat => (
            HvacModeCommand::new(HvacControlMode::Heat, Some(target_c)),
            "heat",
        ),
        ZoneMode::Cool => (
            HvacModeCommand::new(HvacControlMode::Cool, Some(target_c)),
            "cool",
        ),
        ZoneMode::Auto => (
            HvacModeCommand::auto(
                target_c - THERMOSTAT_AUTO_HALF_GAP_C,
                target_c + THERMOSTAT_AUTO_HALF_GAP_C,
            ),
            "auto",
        ),
    };
    let unit_matches = zone.mode == wanted_mode;
    if unit_matches && runtime.applied_setting == Some((settings.mode, target_f)) {
        return idle(&format!("the unit holds {target_f}F"));
    }
    if !unit_matches
        && runtime
            .last_command_at
            .is_some_and(|at| now - at < config.min_action_interval_seconds as f64)
    {
        return idle("waiting after the last change");
    }
    ZoneDecision::Command {
        command,
        action: if unit_matches {
            "set the unit's thermostat"
        } else {
            "hand the room to the unit's thermostat"
        },
        temp_f: zone
            .room_temp_c
            .map(celsius_to_fahrenheit)
            .unwrap_or(target_f as f64),
    }
}

/// The unit's own setpoint is only a backstop: it must sit above the point
/// where OA stops heating, or the unit would stop before the room got there.
fn heat_start_setpoint_c(zone: &HomeZone, stop_at_f: f64) -> f64 {
    let floor = fahrenheit_to_celsius(stop_at_f) + 1.0;
    round_half_degree(
        zone.heat_setpoint_c
            .unwrap_or(floor)
            .max(floor)
            .clamp(16.0, 28.0),
    )
}

fn cool_start_setpoint_c(zone: &HomeZone, stop_at_f: f64) -> f64 {
    let ceiling = fahrenheit_to_celsius(stop_at_f) - 1.0;
    round_half_degree(
        zone.cool_setpoint_c
            .unwrap_or(ceiling)
            .min(ceiling)
            .clamp(17.0, 30.0),
    )
}

pub fn parse_home_zone(zone: &Value) -> Option<HomeZone> {
    let adapter = zone.get("adapter")?;
    let serial = adapter
        .get("deviceSerial")
        .and_then(Value::as_str)?
        .to_string();
    let status = parse_kumo_adapter_status(adapter).ok()?;
    Some(HomeZone {
        name: zone
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(&serial)
            .to_string(),
        connected: adapter
            .get("connected")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        power: status.power,
        mode: status.mode,
        room_temp_c: adapter.get("roomTemp").and_then(Value::as_f64),
        heat_setpoint_c: status.heat_setpoint_c,
        cool_setpoint_c: status.cool_setpoint_c,
        serial,
    })
}

fn command_setpoint(command: HvacModeCommand) -> Option<f64> {
    command.setpoint_c.or(command.heat_setpoint_c)
}

fn mac_suffix(mac: &str) -> &str {
    &mac[mac.len().saturating_sub(4)..]
}

fn round_half_degree(value: f64) -> f64 {
    (value * 2.0).round() / 2.0
}

fn fahrenheit_to_celsius(value: f64) -> f64 {
    (value - 32.0) * 5.0 / 9.0
}

fn celsius_to_fahrenheit(value: f64) -> f64 {
    value * 9.0 / 5.0 + 32.0
}

fn unix_now() -> f64 {
    Local::now().timestamp_millis() as f64 / 1_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: f64 = 1_000_000.0;

    fn zone(mode: &str) -> HomeZone {
        HomeZone {
            serial: "ZONE1".to_string(),
            name: "Living room".to_string(),
            connected: true,
            power: mode != "off",
            mode: mode.to_string(),
            room_temp_c: Some(20.0),
            heat_setpoint_c: Some(16.0),
            cool_setpoint_c: Some(29.5),
        }
    }

    /// Set to heat at 70F: heat starts at 68.5F and stops at 71.5F.
    fn enabled_settings() -> HomeZoneSettings {
        HomeZoneSettings {
            sensor_mac: Some("AABBCCDDEEFF".to_string()),
            mode: ZoneMode::Heat,
            target_temp_f: 70,
            ..HomeZoneSettings::default()
        }
    }

    fn reading_f(temp_f: f64) -> HomeSensorReading {
        HomeSensorReading {
            temp_c: Some(fahrenheit_to_celsius(temp_f)),
            humidity: Some(50.0),
            co2_ppm: Some(600),
            pm25: Some(3),
            pm10: Some(4),
            battery: Some(100),
            received_at: NOW - 30.0,
        }
    }

    fn decide(mode: &str, temp_f: f64, settings: &HomeZoneSettings) -> ZoneDecision {
        decide_zone(
            &zone(mode),
            settings,
            Some(&reading_f(temp_f)),
            &ZoneRuntime::default(),
            &HomeConfig::default(),
            NOW,
        )
    }

    fn commanded_mode(decision: &ZoneDecision) -> Option<HvacControlMode> {
        match decision {
            ZoneDecision::Command { command, .. } => Some(command.mode),
            ZoneDecision::Idle(_) => None,
        }
    }

    #[test]
    fn heat_runs_one_and_a_half_degrees_either_side_of_the_set_temperature() {
        let settings = enabled_settings();
        assert_eq!(
            commanded_mode(&decide("off", 68.5, &settings)),
            Some(HvacControlMode::Heat)
        );
        assert_eq!(commanded_mode(&decide("off", 69.0, &settings)), None);
        assert_eq!(commanded_mode(&decide("heat", 71.0, &settings)), None);
        assert_eq!(
            commanded_mode(&decide("heat", 71.5, &settings)),
            Some(HvacControlMode::Off)
        );
    }

    #[test]
    fn heat_start_setpoint_sits_above_the_stop_point() {
        // The unit's own setpoint is 16 C; OA stops at 71.5F, 21.9 C.
        let ZoneDecision::Command { command, .. } = decide("off", 64.0, &enabled_settings()) else {
            panic!("expected a command");
        };
        assert_eq!(command.setpoint_c, Some(23.0));
    }

    #[test]
    fn cool_mirrors_heat() {
        let settings = HomeZoneSettings {
            mode: ZoneMode::Cool,
            target_temp_f: 74,
            ..enabled_settings()
        };
        assert_eq!(commanded_mode(&decide("off", 75.0, &settings)), None);
        assert_eq!(
            commanded_mode(&decide("off", 75.5, &settings)),
            Some(HvacControlMode::Cool)
        );
        assert_eq!(commanded_mode(&decide("cool", 73.0, &settings)), None);
        assert_eq!(
            commanded_mode(&decide("cool", 72.5, &settings)),
            Some(HvacControlMode::Off)
        );
    }

    #[test]
    fn auto_heats_below_the_band_cools_above_it_and_stops_at_the_set_temperature() {
        let settings = HomeZoneSettings {
            mode: ZoneMode::Auto,
            ..enabled_settings()
        };
        assert_eq!(
            commanded_mode(&decide("off", 68.5, &settings)),
            Some(HvacControlMode::Heat)
        );
        assert_eq!(
            commanded_mode(&decide("off", 71.5, &settings)),
            Some(HvacControlMode::Cool)
        );
        assert_eq!(commanded_mode(&decide("off", 70.9, &settings)), None);
        assert_eq!(commanded_mode(&decide("heat", 69.9, &settings)), None);
        assert_eq!(
            commanded_mode(&decide("heat", 70.0, &settings)),
            Some(HvacControlMode::Off)
        );
        assert_eq!(commanded_mode(&decide("cool", 70.1, &settings)), None);
        assert_eq!(
            commanded_mode(&decide("cool", 70.0, &settings)),
            Some(HvacControlMode::Off)
        );
        // The unit in its own auto mode is stopped and left to OA.
        assert_eq!(
            commanded_mode(&decide("auto", 70.0, &settings)),
            Some(HvacControlMode::Off)
        );
    }

    fn thermostat(unit_mode: &str, mode: ZoneMode, runtime: &ZoneRuntime) -> ZoneDecision {
        let settings = HomeZoneSettings {
            sensor_mac: None,
            mode,
            target_temp_f: 68,
            ..HomeZoneSettings::default()
        };
        decide_zone(
            &zone(unit_mode),
            &settings,
            None,
            runtime,
            &HomeConfig::default(),
            NOW,
        )
    }

    #[test]
    fn a_room_without_a_monitor_hands_its_set_temperature_to_the_unit() {
        let runtime = ZoneRuntime::default();
        match thermostat("off", ZoneMode::Heat, &runtime) {
            ZoneDecision::Command { command, .. } => {
                assert_eq!(command.mode, HvacControlMode::Heat);
                assert_eq!(command.setpoint_c, Some(20.0));
            }
            other => panic!("expected a command, got {other:?}"),
        }
        match thermostat("off", ZoneMode::Auto, &runtime) {
            ZoneDecision::Command { command, .. } => {
                assert_eq!(command.mode, HvacControlMode::Auto);
                assert_eq!(command.heat_setpoint_c, Some(19.0));
                assert_eq!(command.cool_setpoint_c, Some(21.0));
            }
            other => panic!("expected a command, got {other:?}"),
        }
        assert_eq!(
            thermostat("heat", ZoneMode::Off, &runtime),
            ZoneDecision::Idle("off".to_string())
        );
    }

    #[test]
    fn a_room_without_a_monitor_leaves_a_kumo_app_setpoint_alone() {
        let applied = ZoneRuntime {
            applied_setting: Some((ZoneMode::Heat, 68)),
            ..ZoneRuntime::default()
        };
        // Same mode, setting already handed over: whatever setpoint the unit
        // now reports was chosen in the Kumo app.
        assert!(matches!(
            thermostat("heat", ZoneMode::Heat, &applied),
            ZoneDecision::Idle(_)
        ));
        // The unit drifted to another mode with no hold left: put it back.
        assert_eq!(
            commanded_mode(&thermostat("cool", ZoneMode::Heat, &applied)),
            Some(HvacControlMode::Heat)
        );
        // A new room setting goes to the unit even in the same mode.
        assert_eq!(
            commanded_mode(&thermostat("heat", ZoneMode::Cool, &applied)),
            Some(HvacControlMode::Cool)
        );
        let held = ZoneRuntime {
            manual_hold_until: Some(NOW + 60.0),
            ..ZoneRuntime::default()
        };
        assert!(matches!(
            thermostat("cool", ZoneMode::Heat, &held),
            ZoneDecision::Idle(_)
        ));
    }

    #[test]
    fn a_unit_in_another_mode_follows_the_room_setting() {
        let settings = enabled_settings();
        // In band but cooling while the room is set to heat: stop it.
        assert_eq!(
            commanded_mode(&decide("cool", 70.0, &settings)),
            Some(HvacControlMode::Off)
        );
        // Cold and in auto: heat.
        assert_eq!(
            commanded_mode(&decide("auto", 60.0, &settings)),
            Some(HvacControlMode::Heat)
        );
    }

    #[test]
    fn automation_stays_idle_when_off_or_without_a_fresh_paired_reading() {
        let settings = HomeZoneSettings {
            mode: ZoneMode::Off,
            ..enabled_settings()
        };
        assert_eq!(
            decide("off", 60.0, &settings),
            ZoneDecision::Idle("off".into())
        );

        let settings = enabled_settings();
        let mut stale = reading_f(60.0);
        stale.received_at = NOW - 3_600.0;
        let decision = decide_zone(
            &zone("off"),
            &settings,
            Some(&stale),
            &ZoneRuntime::default(),
            &HomeConfig::default(),
            NOW,
        );
        assert_eq!(decision, ZoneDecision::Idle("monitor is offline".into()));
    }

    #[test]
    fn manual_hold_and_dwell_block_writes() {
        let settings = enabled_settings();
        let held = ZoneRuntime {
            manual_hold_until: Some(NOW + 60.0),
            ..ZoneRuntime::default()
        };
        let decision = decide_zone(
            &zone("off"),
            &settings,
            Some(&reading_f(60.0)),
            &held,
            &HomeConfig::default(),
            NOW,
        );
        assert_eq!(commanded_mode(&decision), None);

        let recent = ZoneRuntime {
            last_command_at: Some(NOW - 60.0),
            ..ZoneRuntime::default()
        };
        let decision = decide_zone(
            &zone("off"),
            &settings,
            Some(&reading_f(60.0)),
            &recent,
            &HomeConfig::default(),
            NOW,
        );
        assert_eq!(commanded_mode(&decision), None);
    }

    #[test]
    fn a_mode_changed_outside_oa_starts_a_hold() {
        let mut runtime = ZoneRuntime::default();
        assert!(!note_reported_mode(&mut runtime, "off", NOW, 7_200.0));
        assert!(!note_reported_mode(
            &mut runtime,
            "off",
            NOW + 60.0,
            7_200.0
        ));
        assert!(note_reported_mode(
            &mut runtime,
            "heat",
            NOW + 120.0,
            7_200.0
        ));
        assert_eq!(runtime.manual_hold_until, Some(NOW + 120.0 + 7_200.0));
        assert_eq!(runtime.expected_mode.as_deref(), Some("heat"));
    }

    #[test]
    fn a_mode_lagging_our_own_command_is_not_a_manual_change() {
        let mut runtime = ZoneRuntime {
            expected_mode: Some("heat".to_string()),
            last_command_at: Some(NOW),
            ..ZoneRuntime::default()
        };
        assert!(!note_reported_mode(
            &mut runtime,
            "off",
            NOW + 60.0,
            7_200.0
        ));
        assert_eq!(runtime.manual_hold_until, None);
        // Past the settle window the old mode counts as a change by hand.
        assert!(note_reported_mode(
            &mut runtime,
            "off",
            NOW + 600.0,
            7_200.0
        ));
    }

    #[test]
    fn zone_settings_reject_an_out_of_range_set_temperature() {
        let mut settings = HomeZoneSettings::default();
        settings.validate().expect("defaults are valid");
        settings.target_temp_f = MAX_TARGET_TEMP_F + 1;
        assert!(settings.validate().is_err());
    }

    #[test]
    fn a_saved_heat_band_becomes_a_set_temperature() {
        let mut settings: HomeZoneSettings = serde_json::from_value(json!({
            "sensor_mac": "AABBCCDDEEFF",
            "automation_enabled": true,
            "heat_on_temp_f": 66,
            "heat_off_temp_f": 69,
            "cool_enabled": false
        }))
        .expect("legacy settings");
        settings.migrate();
        assert_eq!(settings.mode, ZoneMode::Heat);
        assert_eq!(settings.target_temp_f, 68);
        let saved = serde_json::to_value(&settings).expect("serialize");
        assert!(saved.get("heat_on_temp_f").is_none());

        let mut off: HomeZoneSettings = serde_json::from_value(json!({
            "automation_enabled": false,
            "heat_on_temp_f": 66,
            "heat_off_temp_f": 69
        }))
        .expect("legacy settings");
        off.migrate();
        assert_eq!(off.mode, ZoneMode::Off);
    }

    #[test]
    fn named_zones_come_first() {
        let mut a = zone("off");
        a.name = "Living room".into();
        let mut b = zone("off");
        b.name = "Kids bedroom".into();
        let mut c = zone("off");
        c.name = "Sunroom".into();
        let zones = vec![a, b, c];
        let ordered = order_zones(&zones, &["kids BEDROOM".to_string()]);
        let names: Vec<&str> = ordered.iter().map(|zone| zone.name.as_str()).collect();
        assert_eq!(names, ["Kids bedroom", "Living room", "Sunroom"]);
    }

    #[test]
    fn parses_a_kumo_zone() {
        let raw = json!({
            "name": "Guest room",
            "adapter": {
                "deviceSerial": "SERIAL1",
                "roomTemp": 21,
                "spCool": 23,
                "spHeat": 20,
                "power": 1,
                "operationMode": "heat",
                "connected": true
            }
        });
        let zone = parse_home_zone(&raw).expect("zone");
        assert_eq!(zone.serial, "SERIAL1");
        assert_eq!(zone.name, "Guest room");
        assert_eq!(zone.mode, "heat");
        assert!(zone.connected);
        assert_eq!(zone.room_temp_c, Some(21.0));
        assert_eq!(zone.heat_setpoint_c, Some(20.0));
    }
}
