//! The house: Qingping monitors on the shared MQTT broker, and the zones of a
//! second Kumo site on the office account.
//!
//! Each zone can be paired with one monitor. A paired zone with automation
//! switched on runs the office's temperature band against the monitor's
//! reading, not against the indoor unit's coarse whole-degree sensor: heat
//! starts at or below `heat_on`, the unit is switched off at `heat_off`, and
//! likewise for cooling when cooling is enabled for the zone.
//!
//! A change made in the Kumo app, by a Kumo routine or on the remote -- a mode
//! or set temperature the server did not set -- pauses OA for that room until
//! the room is changed in the house app or by a schedule. A command from the
//! web Home tab's unit controls holds the room for `home.manual_hold_minutes`.
//!
//! A room whose monitor is offline is handed to the unit's own thermostat, as
//! a room without a monitor is, and taken back when the monitor returns.
//!
//! A room can warm up first: for its first half hour it runs
//! `WARM_UP_BOOST_F` above its set temperature, then eases down to it over
//! two hours, so that walls, floor and bedding are warm and not only the air.
//!
//! Routines set rooms at times of day, the way a scene does. They are saved
//! with the home settings and edited from the house app; `home.schedules` in
//! config seeds them once.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, RwLock},
    time::Duration,
};

use anyhow::{Result, anyhow, bail};
use chrono::{Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{sync::Mutex as AsyncMutex, task::JoinHandle, time};

use crate::{
    config::{AppConfig, HomeConfig, HomeSceneRoomConfig, MitsubishiConfig},
    db::{self, HomeActionRow, HomeHistoryPoint, HomeSensorRow},
    garage::{ConfirmNeeded, Garage, GarageAction, GarageDoor},
    home_alerts::{self, AlertInputs, DoorInput, HomeAlert, MonitorInput, RoomInput},
    hubspace::{HubspaceClient, Plug},
    hvac::{
        HvacControlMode, HvacModeCommand, parse_kumo_adapter_status, read_kumo_site_zones,
        send_kumo_zone_command,
    },
    philips::{LockStatus, PhilipsClient},
    pollen::{self, PollenToday},
    qingping::{QingpingReading, normalize_device_mac, payload_battery, payload_sample_timestamp},
};

pub const HOME_SETTINGS_KEY: &str = "home_settings";
/// After the server commands a zone, Kumo can take a while to report the new
/// mode. A different mode seen within this window is not treated as a change
/// made by hand.
const COMMAND_SETTLE_SECONDS: f64 = 5.0 * 60.0;
/// Kumo reports set temperatures in half degrees C, exactly as sent. A
/// reported set temperature further than this from the one OA sent was
/// changed outside OA.
const SETPOINT_TOLERANCE_C: f64 = 0.25;
/// What a room paused by a Kumo-side change reports as its status.
const PAUSED_BY_KUMO: &str = "set in the Kumo app or on the remote";
const MAX_ROUTINES: usize = 50;
const RECENT_ACTION_LIMIT: usize = 30;
const MIN_TARGET_TEMP_F: i64 = 55;
const MAX_TARGET_TEMP_F: i64 = 85;
const DEFAULT_TARGET_TEMP_F: i64 = 68;
/// A room set to heat starts this far below its set temperature and stops
/// this far above it (the other way round for cool).
const BAND_HALF_WIDTH_F: f64 = 1.5;
/// How far above its set temperature a room warming up runs at first.
const WARM_UP_BOOST_F: i64 = 8;
const WARM_UP_MAX_F: i64 = HOT_F as i64;
const WARM_UP_HOLD_SECONDS: f64 = 30.0 * 60.0;
/// After the hold the extra heat shrinks to nothing over this long.
const WARM_UP_EASE_SECONDS: f64 = 2.0 * 60.0 * 60.0;
/// Below this the house reads as cold.
const COLD_F: f64 = 68.0;
/// Above this the house reads as hot. A warm-up never aims higher.
const HOT_F: f64 = 82.0;
/// Between seasons the house heats below this average and cools above it,
/// switching only once the average is this far past it.
const DIRECTION_SWITCH_MARGIN_F: f64 = 2.0;

/// One outdoor unit serves every room, so the whole house either heats or
/// cools; no two rooms may run opposite ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HouseDirection {
    Heat,
    Cool,
}

impl HouseDirection {
    fn zone_mode(self) -> ZoneMode {
        match self {
            Self::Heat => ZoneMode::Heat,
            Self::Cool => ZoneMode::Cool,
        }
    }

    /// The Kumo mode a unit runs in this direction.
    fn unit_mode(self) -> &'static str {
        match self {
            Self::Heat => "heat",
            Self::Cool => "cool",
        }
    }

    /// Whether a unit in this Kumo mode runs the other way. The outdoor unit
    /// serves one direction at a time.
    fn opposed_by(self, unit_mode: &str) -> bool {
        match self {
            Self::Heat => matches!(unit_mode, "cool" | "dry"),
            Self::Cool => unit_mode == "heat",
        }
    }
}

/// The mode OA last knows a unit to be in: the mode it just commanded until
/// Kumo reports it, else the reported one.
fn known_unit_mode<'a>(zone: &'a HomeZone, runtime: Option<&'a ZoneRuntime>) -> &'a str {
    runtime
        .and_then(|runtime| runtime.expected_mode.as_deref())
        .unwrap_or(&zone.mode)
}

/// Which way the house runs. November to March it heats and June to
/// September it cools, unless the rooms average hot or cold against the
/// season. In April, May and October it goes by the average: heat when it
/// is nearer cold than hot. With no readings it keeps its last direction,
/// else heats.
pub fn choose_direction(
    month: u32,
    average_f: Option<f64>,
    previous: Option<HouseDirection>,
) -> HouseDirection {
    use HouseDirection::{Cool, Heat};
    let Some(average_f) = average_f else {
        return previous.unwrap_or(match month {
            6..=9 => Cool,
            _ => Heat,
        });
    };
    match month {
        11 | 12 | 1..=3 => {
            if average_f > HOT_F {
                Cool
            } else {
                Heat
            }
        }
        6..=9 => {
            if average_f < COLD_F {
                Heat
            } else {
                Cool
            }
        }
        _ => {
            let middle = (COLD_F + HOT_F) / 2.0;
            match previous {
                Some(Cool) if average_f > middle - DIRECTION_SWITCH_MARGIN_F => Cool,
                Some(Heat) if average_f < middle + DIRECTION_SWITCH_MARGIN_F => Heat,
                _ if average_f < middle => Heat,
                _ => Cool,
            }
        }
    }
}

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

/// What a room is set to: off, or on at `target_temp_f`. Auto, heat and cool
/// all mean on; whether the room heats or cools is the house's
/// [`HouseDirection`], since one outdoor unit serves every room. With a
/// paired monitor, OA switches the unit on and off around the set
/// temperature; without one, the unit's own thermostat holds it.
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
    /// Unix seconds the room's last warm-up started; none when it was
    /// cancelled or the room was turned off.
    pub warm_up_started_at: Option<f64>,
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
            warm_up_started_at: None,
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

    /// The warm-up under way, if the room is in one. Only a heating house
    /// warms rooms up.
    fn warm_up(&self, now: f64, direction: HouseDirection) -> Option<WarmUpView> {
        let started_at = self
            .warm_up_started_at
            .filter(|_| self.mode != ZoneMode::Off && direction == HouseDirection::Heat)?;
        let holds_until = started_at + WARM_UP_HOLD_SECONDS;
        let ends_at = holds_until + WARM_UP_EASE_SECONDS;
        if now >= ends_at {
            return None;
        }
        let share = ((ends_at - now) / WARM_UP_EASE_SECONDS).min(1.0);
        let boosted_f = self.target_temp_f + (WARM_UP_BOOST_F as f64 * share).round() as i64;
        Some(WarmUpView {
            target_temp_f: boosted_f.min(WARM_UP_MAX_F).max(self.target_temp_f),
            holds_until,
            ends_at,
        })
    }

    /// The settings as automation should act on them now: the set
    /// temperature raised while the room warms up.
    fn in_effect(mut self, now: f64, direction: HouseDirection) -> Self {
        if let Some(warm_up) = self.warm_up(now, direction) {
            self.target_temp_f = warm_up.target_temp_f;
        }
        self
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

/// A warm-up under way.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct WarmUpView {
    /// What the room is heated to right now.
    pub target_temp_f: i64,
    /// When it starts easing down to the room's set temperature.
    pub holds_until: f64,
    /// When it is back at the room's set temperature.
    pub ends_at: f64,
}

/// Partial update from the app. `sensor_mac: ""` unpairs the zone.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct HomeZoneSettingsUpdate {
    pub sensor_mac: Option<String>,
    pub mode: Option<String>,
    pub target_temp_f: Option<i64>,
    /// true warms the room up (one already under way carries on), false
    /// goes straight to its set temperature.
    pub warm_up: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeSettings {
    /// Keyed by Kumo device serial.
    pub zones: BTreeMap<String, HomeZoneSettings>,
    /// Keyed by normalized MAC.
    pub sensor_names: BTreeMap<String, String>,
    /// Kumo serials of rooms changed in the Kumo app, by a Kumo routine or on
    /// the remote. OA leaves them alone until they are changed in the house
    /// app or by a schedule.
    pub paused_by_kumo: BTreeSet<String>,
    /// Rooms set at times of day. `None` until first saved or seeded from
    /// `home.schedules`.
    pub routines: Option<Vec<HomeRoutine>>,
    /// Every routine is paused, e.g. for a vacation.
    pub routines_paused: bool,
    /// A local date (`YYYY-MM-DD`): the pause ends at the start of that day.
    /// Without one it lasts until switched off.
    pub routines_paused_until: Option<String>,
}

/// At `at` (local `HH:MM`, every day) the rooms are set as listed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HomeRoutine {
    /// Assigned by the server when empty.
    #[serde(default)]
    pub id: String,
    pub at: String,
    #[serde(default = "routine_enabled_default")]
    pub enabled: bool,
    pub rooms: Vec<HomeRoutineRoom>,
}

fn routine_enabled_default() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HomeRoutineRoom {
    /// Kumo device serial.
    pub serial: String,
    pub mode: ZoneMode,
    /// Absent keeps the room's set temperature.
    #[serde(default)]
    pub target_temp_f: Option<i64>,
    /// Warm the room up first.
    #[serde(default)]
    pub warm_up: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ZoneRuntime {
    /// The mode the server last set or accepted; a different reported mode
    /// outside the settle window means someone changed it by hand.
    pub expected_mode: Option<String>,
    /// The heat or cool set temperature the server last sent or accepted
    /// for `expected_mode`; none while the unit is off or in auto.
    pub expected_setpoint_c: Option<f64>,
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
    /// Whether the lock itself reported the state shown, rather than OA
    /// having just commanded it or the report being unclear.
    lock_confirmed: bool,
    /// The last lock command sent.
    lock_command: Option<LockCommand>,
    /// When each alert condition that holds now began, by condition key.
    alert_since: HashMap<String, f64>,
    pollen: Option<PollenToday>,
    pollen_error: Option<String>,
    hearts: Option<Hearts>,
    /// Which way the house runs, chosen at each pass.
    direction: Option<HouseDirection>,
    plugs: Vec<Plug>,
    plugs_error: Option<String>,
}

/// A lock or unlock OA sent.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LockCommand {
    locked: bool,
    at: f64,
    /// The cloud took it, and the lock has not reported that state yet.
    awaiting_report: bool,
}

/// The lock state to show for a fresh `report`, and whether the lock itself
/// reported it.
///
/// The cloud hears from the lock some seconds after a command, and between
/// the two states it can report a code that says neither. Until the lock has
/// reported, the state OA commanded stands. An unclear report never turns an
/// unlocked door into an unknown one, and a commanded "locked" stands on its
/// own only for [`LOCK_REPORT_SECONDS`]: after that the lock has to say so.
fn lock_state_to_show(
    report: LockStatus,
    shown: Option<&LockStatus>,
    command: Option<LockCommand>,
    now: f64,
) -> (LockStatus, bool) {
    let awaited =
        command.filter(|command| command.awaiting_report && now - command.at < LOCK_REPORT_SECONDS);
    let as_commanded = |command: LockCommand| LockStatus {
        locked: Some(command.locked),
        state_changed_at: Some(command.at as i64),
        ..report.clone()
    };
    match (report.locked, awaited) {
        (Some(locked), Some(command)) if locked != command.locked => (as_commanded(command), false),
        (Some(_), _) => (report, true),
        (None, Some(command)) => (as_commanded(command), false),
        (None, None) => match shown {
            Some(shown) if shown.locked == Some(false) => (
                LockStatus {
                    locked: Some(false),
                    state_changed_at: shown.state_changed_at,
                    ..report
                },
                false,
            ),
            _ => (report, false),
        },
    }
}

/// The last hearts someone sent: every other phone rains hearts once.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Hearts {
    /// Unix milliseconds it was sent; newer hearts have a larger id.
    pub id: i64,
    pub sent_at: f64,
}

/// Resolves configured groups against the rooms Kumo reports. A group with
/// no room it can find is left out.
fn group_views(
    groups: &[crate::config::HomeGroupConfig],
    zones: &[HomeZoneView],
) -> Vec<HomeGroupView> {
    groups
        .iter()
        .filter(|group| !group.id.trim().is_empty())
        .filter_map(|group| {
            let serials: Vec<String> = zones
                .iter()
                .filter(|view| {
                    group.rooms.is_empty()
                        || group
                            .rooms
                            .iter()
                            .any(|room| room.trim().eq_ignore_ascii_case(view.zone.name.trim()))
                })
                .map(|view| view.zone.serial.clone())
                .collect();
            if serials.is_empty() {
                return None;
            }
            Some(HomeGroupView {
                id: group.id.clone(),
                name: if group.name.trim().is_empty() {
                    group.id.clone()
                } else {
                    group.name.clone()
                },
                serials,
            })
        })
        .collect()
}

fn minutes_of_day(time: &chrono::DateTime<Local>) -> u32 {
    time.hour() * 60 + time.minute()
}

/// Minutes past midnight for `HH:MM`.
fn parse_clock(value: &str) -> Option<u32> {
    let (hours, minutes) = value.trim().split_once(':')?;
    let (hours, minutes): (u32, u32) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Whether `minute` falls in `HH:MM-HH:MM`, which may run past midnight.
fn in_hours(hours: &str, minute: u32) -> bool {
    let Some((start, end)) = hours.split_once('-') else {
        return false;
    };
    let (Some(start), Some(end)) = (parse_clock(start), parse_clock(end)) else {
        return false;
    };
    if start <= end {
        (start..end).contains(&minute)
    } else {
        minute >= start || minute < end
    }
}

/// The group whose hours cover now, or `off` when the rooms already average
/// nearer warm than cold while the house heats (nearer cool than hot while
/// it cools).
fn suggest_group(
    groups: &[crate::config::HomeGroupConfig],
    minute: u32,
    direction: Option<HouseDirection>,
    average_f: Option<f64>,
) -> Option<String> {
    let group = groups
        .iter()
        .find(|group| !group.id.trim().is_empty() && in_hours(&group.hours, minute))?;
    let middle = (COLD_F + HOT_F) / 2.0;
    let comfortable = match (direction, average_f) {
        (Some(HouseDirection::Heat), Some(average_f)) => average_f > middle,
        (Some(HouseDirection::Cool), Some(average_f)) => average_f < middle,
        _ => false,
    };
    Some(if comfortable {
        "off".to_string()
    } else {
        group.id.clone()
    })
}

/// A one-tap scene as the apps list it.
#[derive(Debug, Clone, Serialize)]
pub struct HomeSceneView {
    pub id: String,
    pub name: String,
    /// The phone turns its nightlight on too.
    pub nightlight: bool,
}

/// A group of rooms as the apps list it, its rooms in app order.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HomeGroupView {
    pub id: String,
    pub name: String,
    pub serials: Vec<String>,
}

/// What a scene did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SceneOutcome {
    pub rooms_set: Vec<String>,
    pub door_locked: bool,
    /// Parts that failed; the rest still ran.
    pub errors: Vec<String>,
}

/// A room's last hours, for the graph in the room sheet.
#[derive(Debug, Clone, Serialize)]
pub struct ZoneHistory {
    pub serial: String,
    pub hours: u32,
    /// Ten-minute averages from the paired monitor, oldest first. Empty for a
    /// room without one.
    pub points: Vec<HomeHistoryPoint>,
    /// Heat, cool and off commands in the window, oldest first.
    pub actions: Vec<HomeHistoryAction>,
    pub target_temp_f: i64,
    pub mode: ZoneMode,
}

#[derive(Debug, Clone, Serialize)]
pub struct HomeHistoryAction {
    /// Unix seconds.
    pub at: f64,
    pub action: String,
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
    /// Smart plugs, when `hubspace` is configured.
    plugs: Option<Arc<HubspaceClient>>,
    /// The garage door, when `home.garage.topic_prefix` is set.
    garage: Option<Arc<Garage>>,
    /// Unix seconds the server started; a monitor never heard from counts as
    /// silent since then.
    started_at: f64,
}

/// The front door lock as the Home tab shows it.
#[derive(Debug, Clone, Serialize)]
pub struct HomeLockView {
    #[serde(flatten)]
    pub status: Option<LockStatus>,
    pub updated_at: Option<f64>,
    pub error: Option<String>,
    /// The lock itself reported this state. False just after a command, or
    /// while its reports are unclear.
    pub confirmed: bool,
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
    /// A warm-up starts this far above a room's set temperature, but never
    /// aims above `warm_up_max_f`.
    pub warm_up_boost_f: i64,
    pub warm_up_max_f: i64,
    pub min_target_temp_f: i64,
    pub max_target_temp_f: i64,
    /// Absent when no lock is configured.
    pub lock: Option<HomeLockView>,
    pub scenes: Vec<HomeSceneView>,
    pub groups: Vec<HomeGroupView>,
    /// Whether the house is heating or cooling; absent before the first pass.
    pub direction: Option<HouseDirection>,
    /// The group the apps suggest now (`off` when the house is comfortable
    /// already); absent when no group's hours cover now.
    pub suggested_group: Option<String>,
    /// Conditions the phones notify on, once per id.
    pub alerts: Vec<HomeAlert>,
    /// Today's outdoor pollen; absent without a pollen API key or before the
    /// first fetch.
    pub pollen: Option<PollenToday>,
    pub hearts: Option<Hearts>,
    /// Rooms set at times of day, in time order.
    pub routines: Vec<HomeRoutine>,
    /// Every routine is paused; until `routines_paused_until` (a local date,
    /// the pause ending at the start of it) when set.
    pub routines_paused: bool,
    pub routines_paused_until: Option<String>,
    /// Smart plugs; empty when none are configured or before the first poll.
    pub plugs: Vec<Plug>,
    pub plugs_error: Option<String>,
    /// The garage door; absent when none is configured.
    pub garage: Option<GarageDoor>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HomeZoneView {
    #[serde(flatten)]
    pub zone: HomeZone,
    pub settings: HomeZoneSettings,
    pub sensor: Option<HomeSensorView>,
    pub manual_hold_until: Option<f64>,
    /// Changed in the Kumo app, by a Kumo routine or on the remote: OA leaves
    /// the room alone until it is changed in the house app.
    pub paused_by_kumo: bool,
    pub automation_status: Option<String>,
    /// The room is being heated above its set temperature for a while.
    pub warm_up: Option<WarmUpView>,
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
            plugs: plugs_client(&config.home),
            garage: config.home.garage.enabled().then(|| {
                Arc::new(Garage::new(
                    &config.home.garage.name,
                    &config.home.garage.topic_prefix,
                ))
            }),
            started_at: unix_now(),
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
        let sampled_at = sample_time(payload_sample_timestamp(&reading.raw_data), now);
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
        let alerts = self.current_alerts(now);
        let recent_actions = db::recent_home_actions(&self.database_path, RECENT_ACTION_LIMIT)
            .unwrap_or_else(|error| {
                tracing::warn!("failed to read home actions: {error:#}");
                Vec::new()
            });
        let average_f = self.average_temp_f(now);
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
        let zones: Vec<HomeZoneView> = order_zones(&inner.zones, &self.config.zone_order)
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
                let paused_by_kumo = inner.settings.paused_by_kumo.contains(&zone.serial);
                HomeZoneView {
                    zone: zone.clone(),
                    sensor,
                    manual_hold_until: runtime
                        .and_then(|runtime| runtime.manual_hold_until)
                        .filter(|until| *until > now),
                    paused_by_kumo,
                    warm_up: settings
                        .warm_up(now, inner.direction.unwrap_or(HouseDirection::Heat))
                        .filter(|_| !paused_by_kumo),
                    automation_status: runtime.and_then(|runtime| runtime.status.clone()),
                    activity: zone_activity(zone, &settings),
                    settings,
                }
            })
            .collect();

        let groups = group_views(&self.config.groups, &zones);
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
            warm_up_boost_f: WARM_UP_BOOST_F,
            warm_up_max_f: WARM_UP_MAX_F,
            min_target_temp_f: MIN_TARGET_TEMP_F,
            max_target_temp_f: MAX_TARGET_TEMP_F,
            lock: self.door_lock.as_ref().map(|_| HomeLockView {
                status: inner.lock.clone(),
                updated_at: inner.lock_updated_at,
                error: inner.lock_error.clone(),
                confirmed: inner.lock_confirmed,
                allow_unlock: self.config.lock.allow_unlock,
            }),
            scenes: self
                .config
                .scenes
                .iter()
                .filter(|scene| !scene.id.trim().is_empty())
                .map(|scene| HomeSceneView {
                    id: scene.id.clone(),
                    name: if scene.name.trim().is_empty() {
                        scene.id.clone()
                    } else {
                        scene.name.clone()
                    },
                    nightlight: scene.nightlight,
                })
                .collect(),
            groups,
            direction: inner.direction,
            suggested_group: suggest_group(
                &self.config.groups,
                minutes_of_day(&Local::now()),
                inner.direction,
                average_f,
            ),
            alerts,
            pollen: inner.pollen.clone(),
            hearts: inner.hearts,
            routines: sorted_routines(inner.settings.routines.clone().unwrap_or_default()),
            routines_paused: inner.settings.routines_paused,
            routines_paused_until: inner.settings.routines_paused_until.clone(),
            plugs: inner.plugs.clone(),
            plugs_error: inner.plugs_error.clone(),
            garage: self.garage.as_ref().map(|garage| garage.door()),
        }
    }

    /// The alert conditions that hold now, each with the time it began.
    fn current_alerts(&self, now: f64) -> Vec<HomeAlert> {
        let local = Local::now();
        let clock = |at: f64| {
            chrono::DateTime::from_timestamp(at as i64, 0)
                .map(|at| at.with_timezone(&Local).format("%-I:%M %p").to_string())
                .unwrap_or_default()
        };
        let mut inner = self.write();
        let active: HashSet<String> = inner.alert_since.keys().cloned().collect();
        let conditions = {
            let inner = &*inner;
            let stale_after = self.config.sensor_stale_seconds as f64;
            let paired: HashMap<&str, &HomeZone> = inner
                .zones
                .iter()
                .filter_map(|zone| {
                    let mac = inner
                        .settings
                        .zones
                        .get(&zone.serial)?
                        .sensor_mac
                        .as_deref()?;
                    Some((mac, zone))
                })
                .collect();
            let names: Vec<(String, Option<&HomeZone>)> = self
                .sensor_macs()
                .into_iter()
                .map(|mac| {
                    let zone = paired.get(mac.as_str()).copied();
                    (mac, zone)
                })
                .collect();
            let labels: Vec<String> = names
                .iter()
                .map(|(mac, zone)| match zone {
                    Some(zone) => zone.name.clone(),
                    None => self.sensor_view(inner, mac, None, now).name,
                })
                .collect();
            let monitors = names
                .iter()
                .zip(labels.iter())
                .map(|((mac, zone), label)| MonitorInput {
                    mac,
                    label,
                    zone_serial: zone.map(|zone| zone.serial.as_str()),
                    reading: inner.sensors.get(mac),
                })
                .collect();
            let rooms = paired
                .iter()
                .map(|(mac, zone)| RoomInput {
                    serial: &zone.serial,
                    name: &zone.name,
                    reading: inner
                        .sensors
                        .get(*mac)
                        .filter(|reading| now - reading.received_at <= stale_after),
                })
                .collect();
            let inputs = AlertInputs {
                now,
                local_hour: chrono::Timelike::hour(&local),
                server_started_at: self.started_at,
                door: inner.lock.as_ref().map(|lock| DoorInput {
                    locked: lock.locked,
                    state_changed_at: lock.state_changed_at,
                }),
                monitors,
                rooms,
                pollen: inner.pollen.as_ref(),
                pollen_alert_index: self.config.pollen.alert_index,
                clock: &clock,
            };
            home_alerts::evaluate(&self.config.alerts, &inputs, &active)
        };
        let keys: HashSet<&str> = conditions.iter().map(|alert| alert.key.as_str()).collect();
        inner
            .alert_since
            .retain(|key, _| keys.contains(key.as_str()));
        let mut alerts: Vec<HomeAlert> = conditions
            .into_iter()
            .map(|condition| {
                let since = *inner
                    .alert_since
                    .entry(condition.key.clone())
                    .or_insert(now);
                HomeAlert {
                    id: format!("{}:{}", condition.key, since as i64),
                    kind: condition.kind,
                    zone_serial: condition.zone_serial,
                    title: condition.title,
                    body: condition.body,
                    since,
                }
            })
            .collect();
        alerts.sort_by(|a, b| a.since.total_cmp(&b.since));
        alerts
    }

    /// Records hearts for the other phones to rain.
    pub fn send_hearts(&self) -> Hearts {
        let now = unix_now();
        let hearts = Hearts {
            id: (now * 1000.0) as i64,
            sent_at: now,
        };
        self.write().hearts = Some(hearts);
        hearts
    }

    /// Runs a configured scene: sets its rooms and locks the door if asked.
    /// A part that fails is reported and the rest still run.
    pub async fn run_scene(&self, id: &str) -> Result<SceneOutcome> {
        let scene = self
            .config
            .scenes
            .iter()
            .find(|scene| scene.id == id)
            .cloned()
            .ok_or_else(|| anyhow!("unknown scene {id}"))?;
        let label = if scene.name.trim().is_empty() {
            scene.id.clone()
        } else {
            scene.name.clone()
        };
        let mut outcome = SceneOutcome::default();
        (outcome.rooms_set, outcome.errors) = self.set_rooms(&scene.rooms, "app").await;
        if scene.lock_door {
            match self.command_door_lock(true, &label).await {
                Ok(()) => outcome.door_locked = true,
                Err(error) => outcome.errors.push(format!("front door: {error:#}")),
            }
        }
        tracing::info!(
            "scene {label}: rooms {:?}, door locked {}, errors {:?}",
            outcome.rooms_set,
            outcome.door_locked,
            outcome.errors
        );
        Ok(outcome)
    }

    /// Sets each named room's mode and set temperature and acts on it now.
    /// Returns the rooms set and the errors.
    async fn set_rooms(
        &self,
        rooms: &[HomeSceneRoomConfig],
        source: &str,
    ) -> (Vec<String>, Vec<String>) {
        let mut set = Vec::new();
        let mut errors = Vec::new();
        for room in rooms {
            let zone = self
                .read()
                .zones
                .iter()
                .find(|zone| zone.name.trim().eq_ignore_ascii_case(room.name.trim()))
                .cloned();
            let Some(zone) = zone else {
                errors.push(format!("no room called {}", room.name));
                continue;
            };
            match self
                .set_room(
                    &zone.serial,
                    &room.mode,
                    room.target_temp_f,
                    room.warm_up,
                    source,
                )
                .await
            {
                Ok(()) => set.push(zone.name.clone()),
                Err(error) => errors.push(format!("{}: {error:#}", zone.name)),
            }
        }
        (set, errors)
    }

    async fn set_room(
        &self,
        serial: &str,
        mode: &str,
        target_temp_f: Option<i64>,
        warm_up: bool,
        source: &str,
    ) -> Result<()> {
        // A routine or scene that warms rooms up still sets them while the
        // house cools.
        let warm_up = warm_up && self.read().direction != Some(HouseDirection::Cool);
        let update = HomeZoneSettingsUpdate {
            sensor_mac: None,
            mode: Some(mode.to_string()),
            target_temp_f,
            warm_up: (warm_up && ZoneMode::parse(mode) != Some(ZoneMode::Off)).then_some(true),
        };
        self.update_zone_settings(serial, update)?;
        self.apply_zone_now_from(serial, source).await
    }

    /// One routine, run at its time of day.
    pub async fn run_routine(&self, routine: &HomeRoutine) {
        let mut set = Vec::new();
        let mut errors = Vec::new();
        for room in &routine.rooms {
            let name = self
                .zone(&room.serial)
                .map_or_else(|| room.serial.clone(), |zone| zone.name);
            let mode = serde_json::to_value(room.mode)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_else(|| "off".to_string());
            match self
                .set_room(
                    &room.serial,
                    &mode,
                    room.target_temp_f,
                    room.warm_up,
                    "schedule",
                )
                .await
            {
                Ok(()) => set.push(name),
                Err(error) => errors.push(format!("{name}: {error:#}")),
            }
        }
        tracing::info!(
            "home routine {}: rooms {set:?}, errors {errors:?}",
            routine.at
        );
    }

    /// The saved routines that are switched on, none while they are paused.
    /// A pause whose end date has come is ended here.
    fn active_routines(&self, today: chrono::NaiveDate) -> Vec<HomeRoutine> {
        let paused = {
            let inner = self.read();
            pause_in_effect(
                inner.settings.routines_paused,
                inner.settings.routines_paused_until.as_deref(),
                today,
            )
        };
        if paused {
            return Vec::new();
        }
        if self.read().settings.routines_paused {
            tracing::info!("home: routines resume after their pause");
            if let Err(error) = self.pause_routines(false, None) {
                tracing::warn!("failed to end the routines pause: {error:#}");
            }
        }
        self.read()
            .settings
            .routines
            .iter()
            .flatten()
            .filter(|routine| routine.enabled)
            .cloned()
            .collect()
    }

    /// Replaces the routines with `routines`, after checking them against
    /// the rooms Kumo reports. New routines get an id. Returns them in time
    /// order.
    pub fn save_routines(&self, routines: Vec<HomeRoutine>) -> Result<Vec<HomeRoutine>> {
        let mut inner = self.write();
        let serials: HashSet<String> = inner.zones.iter().map(|zone| zone.serial.clone()).collect();
        let routines = checked_routines(routines, &serials, unix_now())?;
        let mut next = inner.settings.clone();
        next.routines = Some(routines.clone());
        db::set_setting(&self.database_path, HOME_SETTINGS_KEY, &next)?;
        inner.settings = next;
        Ok(sorted_routines(routines))
    }

    /// Pauses every routine, until the start of `until` (a local date after
    /// today) when given, or resumes them.
    pub fn pause_routines(&self, paused: bool, until: Option<String>) -> Result<()> {
        let until = match until
            .as_deref()
            .map(str::trim)
            .filter(|date| !date.is_empty())
        {
            Some(date) if paused => {
                let date = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                    .map_err(|_| anyhow!("the pause's end date {date:?} is not YYYY-MM-DD"))?;
                if date <= Local::now().date_naive() {
                    bail!("the pause must end after today");
                }
                Some(date.format("%Y-%m-%d").to_string())
            }
            _ => None,
        };
        let mut inner = self.write();
        let mut next = inner.settings.clone();
        next.routines_paused = paused;
        next.routines_paused_until = until;
        db::set_setting(&self.database_path, HOME_SETTINGS_KEY, &next)?;
        inner.settings = next;
        Ok(())
    }

    /// Turns `home.schedules` into saved routines the first time the rooms
    /// are known. After that the saved routines are the only ones.
    fn seed_routines(&self, inner: &mut HomeInner) {
        if inner.settings.routines.is_some() || self.config.schedules.is_empty() {
            return;
        }
        let mut routines = Vec::new();
        for (index, schedule) in self.config.schedules.iter().enumerate() {
            let mut rooms = Vec::new();
            for room in &schedule.rooms {
                let zone = inner
                    .zones
                    .iter()
                    .find(|zone| zone.name.trim().eq_ignore_ascii_case(room.name.trim()));
                match (zone, ZoneMode::parse(&room.mode)) {
                    (Some(zone), Some(mode)) => rooms.push(HomeRoutineRoom {
                        serial: zone.serial.clone(),
                        mode,
                        target_temp_f: room.target_temp_f,
                        warm_up: room.warm_up,
                    }),
                    _ => tracing::warn!(
                        "home.schedules at {}: skipped room {:?} ({:?})",
                        schedule.at,
                        room.name,
                        room.mode
                    ),
                }
            }
            routines.push(HomeRoutine {
                id: format!("r{}", index + 1),
                at: schedule.at.clone(),
                enabled: true,
                rooms,
            });
        }
        let serials: HashSet<String> = inner.zones.iter().map(|zone| zone.serial.clone()).collect();
        // One unusable schedule must not stop the others.
        let routines: Vec<HomeRoutine> = routines
            .into_iter()
            .filter(
                |routine| match checked_routines(vec![routine.clone()], &serials, 0.0) {
                    Ok(_) => true,
                    Err(error) => {
                        tracing::warn!("home.schedules: skipped one: {error:#}");
                        false
                    }
                },
            )
            .collect();
        match checked_routines(routines, &serials, unix_now()) {
            Ok(routines) => {
                let mut next = inner.settings.clone();
                next.routines = Some(routines);
                match db::set_setting(&self.database_path, HOME_SETTINGS_KEY, &next) {
                    Ok(()) => {
                        tracing::info!("home: saved home.schedules as routines");
                        inner.settings = next;
                    }
                    Err(error) => tracing::warn!("failed to save seeded routines: {error:#}"),
                }
            }
            Err(error) => tracing::warn!("home.schedules not usable as routines: {error:#}"),
        }
    }

    /// A room's last `hours`, from its paired monitor and the commands sent.
    pub fn zone_history(&self, serial: &str, hours: u32) -> Result<ZoneHistory> {
        let hours = hours.clamp(1, 72);
        let settings = {
            let inner = self.read();
            if !inner.zones.iter().any(|zone| zone.serial == serial) {
                bail!("unknown home zone {serial}");
            }
            inner
                .settings
                .zones
                .get(serial)
                .cloned()
                .unwrap_or_default()
        };
        let since = Local::now() - chrono::Duration::hours(hours as i64);
        let since = since.format("%Y-%m-%d %H:%M:%S").to_string();
        let points = match settings.sensor_mac.as_deref() {
            Some(mac) => db::home_sensor_history(&self.database_path, mac, &since)?,
            None => Vec::new(),
        };
        let actions = db::home_actions_since(&self.database_path, serial, &since)?
            .into_iter()
            .filter_map(|row| {
                Some(HomeHistoryAction {
                    at: local_timestamp(&row.timestamp)?,
                    action: row.action,
                })
            })
            .collect();
        Ok(ZoneHistory {
            serial: serial.to_string(),
            hours,
            points,
            actions,
            target_temp_f: settings.target_temp_f,
            mode: settings.mode,
        })
    }

    pub fn pollen_enabled(&self) -> bool {
        self.config.enabled && self.config.pollen.enabled()
    }

    pub async fn refresh_pollen(&self) {
        match pollen::fetch_today(&self.config.pollen, unix_now()).await {
            Ok(today) => {
                let mut inner = self.write();
                inner.pollen = Some(today);
                inner.pollen_error = None;
            }
            Err(error) => {
                tracing::warn!("pollen fetch failed: {error:#}");
                self.write().pollen_error = Some(format!("{error:#}"));
            }
        }
    }

    pub fn has_plugs(&self) -> bool {
        self.plugs.is_some()
    }

    /// Reads the plugs from the HubSpace cloud.
    pub async fn refresh_plugs(&self) {
        let Some(client) = self.plugs.clone() else {
            return;
        };
        let result = client.plugs().await;
        let mut inner = self.write();
        match result {
            Ok(plugs) => {
                inner.plugs = plugs;
                inner.plugs_error = None;
            }
            Err(error) => {
                tracing::warn!("smart plug poll failed: {error:#}");
                inner.plugs_error = Some(format!("{error:#}"));
            }
        }
    }

    pub fn has_garage(&self) -> bool {
        self.garage.is_some()
    }

    /// Listens to the garage door's board, when one is configured.
    pub fn start_garage(
        &self,
        mqtt_host: &str,
        mqtt_port: u16,
        credentials: Option<(String, String)>,
    ) -> Option<JoinHandle<()>> {
        let garage = self.garage.clone()?;
        if !self.enabled() {
            return None;
        }
        Some(crate::garage::start(
            garage,
            mqtt_host,
            mqtt_port,
            credentials,
        ))
    }

    /// Opens, closes or stops the garage door from the apps. Never called by
    /// automation. Anything that brings the door down is refused (with
    /// `ConfirmNeeded`) unless the user `confirmed` it. Every command is
    /// logged, sent or not.
    pub async fn command_garage(
        &self,
        action: GarageAction,
        confirmed: bool,
        requested_by: &str,
    ) -> Result<()> {
        let garage = self
            .garage
            .clone()
            .ok_or_else(|| anyhow!("no garage door is configured"))?;
        let result = if garage.lowers_door(action) && !confirmed {
            Err(anyhow::Error::new(ConfirmNeeded))
        } else {
            garage.command(action).await
        };
        let name = garage.door().name;
        let row = HomeActionRow {
            timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            zone_serial: "garage".to_string(),
            zone_name: Some(name.clone()),
            action: if result.is_ok() {
                format!("garage {}", action.describe())
            } else {
                format!("garage {} refused", action.describe())
            },
            setpoint_c: None,
            temp_c: None,
            source: "manual".to_string(),
            reason: Some(match &result {
                Ok(()) => format!("Home tab ({requested_by})"),
                Err(error) => format!("Home tab ({requested_by}): {error:#}"),
            }),
        };
        if let Err(error) = db::insert_home_action(&self.database_path, &row) {
            tracing::warn!("failed to log garage command: {error:#}");
        }
        result?;
        tracing::info!("garage {name}: {} by {requested_by}", action.describe());
        Ok(())
    }

    /// Turns a plug on or off from the apps. Never called by automation.
    pub async fn command_plug(&self, id: &str, on: bool, requested_by: &str) -> Result<()> {
        let client = self
            .plugs
            .clone()
            .ok_or_else(|| anyhow!("no smart plugs are configured"))?;
        let known = self.read().plugs.iter().find(|plug| plug.id == id).cloned();
        let plug = match known {
            Some(plug) => plug,
            None => client
                .plugs()
                .await?
                .into_iter()
                .find(|plug| plug.id == id)
                .ok_or_else(|| anyhow!("no smart plug {id}"))?,
        };
        let result = client.set_power(&plug, on).await;
        let action = if on { "on" } else { "off" };
        let row = HomeActionRow {
            timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            zone_serial: format!("plug-{}", plug.id),
            zone_name: Some(plug.name.clone()),
            action: if result.is_ok() {
                format!("plug {action}")
            } else {
                format!("plug {action} failed")
            },
            setpoint_c: None,
            temp_c: None,
            source: "manual".to_string(),
            reason: Some(format!("Home tab ({requested_by})")),
        };
        if let Err(error) = db::insert_home_action(&self.database_path, &row) {
            tracing::warn!("failed to log smart plug command: {error:#}");
        }
        result?;
        tracing::info!("smart plug {} turned {action} by {requested_by}", plug.name);
        if let Some(current) = self.write().plugs.iter_mut().find(|plug| plug.id == id) {
            current.on = Some(on);
        }
        let home = self.clone();
        tokio::spawn(async move {
            time::sleep(Duration::from_secs(PLUG_CONFIRM_DELAY_SECONDS)).await;
            home.refresh_plugs().await;
        });
        Ok(())
    }

    pub fn has_door_lock(&self) -> bool {
        self.door_lock.is_some()
    }

    /// Reads the lock's state from the Philips cloud.
    pub async fn refresh_door_lock(&self) {
        let Some(client) = self.door_lock.clone() else {
            return;
        };
        let asked_at = unix_now();
        let result = client.lock_status().await;
        let mut inner = self.write();
        match result {
            Ok(report) => {
                if inner.lock.as_ref().map(|lock| lock.open_status) != Some(report.open_status) {
                    tracing::info!("front door reports openStatus {:?}", report.open_status);
                }
                // A report read before a command says nothing about it.
                if inner
                    .lock_command
                    .is_some_and(|command| command.at > asked_at)
                {
                    return;
                }
                let (status, confirmed) =
                    lock_state_to_show(report, inner.lock.as_ref(), inner.lock_command, unix_now());
                if confirmed && let Some(command) = inner.lock_command.as_mut() {
                    command.awaiting_report = false;
                }
                inner.lock = Some(status);
                inner.lock_confirmed = confirmed;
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
        let (status, last) = {
            let inner = self.read();
            (inner.lock.clone(), inner.lock_command)
        };
        // The lock needs a few seconds between commands. A repeat of the one
        // just sent is done already; the opposite one waits its turn.
        if let Some(last) = last {
            let wait = LOCK_COMMAND_INTERVAL_SECONDS - (unix_now() - last.at);
            if wait > 0.0 {
                if last.locked == locked && last.awaiting_report {
                    return Ok(());
                }
                time::sleep(Duration::from_secs_f64(
                    wait.min(LOCK_COMMAND_INTERVAL_SECONDS),
                ))
                .await;
            }
        }
        let status = match status {
            Some(status) => status,
            None => client.lock_status().await?,
        };
        if status.gateway {
            bail!("this lock is behind a Philips gateway, which OA does not drive");
        }
        let action = if locked { "lock" } else { "unlock" };
        let result = client.set_locked(&status.esn, locked).await;
        let now = unix_now();
        let command = LockCommand {
            locked,
            at: now,
            awaiting_report: result.is_ok(),
        };
        self.write().lock_command = Some(command);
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
            inner.lock_confirmed = false;
        }
        // The cloud learns the new state from the lock a few seconds later:
        // ask until it has, rather than at the next regular poll.
        let home = self.clone();
        tokio::spawn(async move {
            while unix_now() - now < LOCK_REPORT_SECONDS + LOCK_CONFIRM_INTERVAL_SECONDS as f64 {
                time::sleep(Duration::from_secs(LOCK_CONFIRM_INTERVAL_SECONDS)).await;
                if home.read().lock_command != Some(command) {
                    return;
                }
                home.refresh_door_lock().await;
            }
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
        let site = match result {
            Ok(site) => site,
            Err(error) => {
                self.write().kumo_error = Some(format!("{error:#}"));
                return Err(error);
            }
        };
        let mut zones: Vec<HomeZone> = site.zones.iter().filter_map(parse_home_zone).collect();
        let now = unix_now();
        let mut external_changes = Vec::new();
        {
            let mut inner = self.write();
            for zone in &mut zones {
                if site.unread.contains(&zone.serial) {
                    // The list alone can be most of an hour out of date:
                    // keep what the unit last said, and read nothing into it.
                    if let Some(known) = inner.zones.iter().find(|z| z.serial == zone.serial) {
                        *zone = HomeZone {
                            connected: zone.connected,
                            ..known.clone()
                        };
                    }
                    continue;
                }
                let runtime = inner.runtime.entry(zone.serial.clone()).or_default();
                if note_reported(runtime, zone, now) {
                    external_changes.push(zone.clone());
                }
            }
            let mut newly_paused = false;
            for zone in &external_changes {
                newly_paused |= inner.settings.paused_by_kumo.insert(zone.serial.clone());
                let runtime = inner.runtime.entry(zone.serial.clone()).or_default();
                runtime.status = Some(PAUSED_BY_KUMO.to_string());
                // Whatever OA handed the unit's thermostat is gone: hand it
                // over afresh once the pause ends.
                runtime.applied_setting = None;
                // Whoever changed the room by hand wants that, not the rest
                // of a warm-up.
                if let Some(settings) = inner.settings.zones.get_mut(&zone.serial) {
                    newly_paused |= settings.warm_up_started_at.take().is_some();
                }
            }
            if newly_paused
                && let Err(error) =
                    db::set_setting(&self.database_path, HOME_SETTINGS_KEY, &inner.settings)
            {
                tracing::warn!("failed to save paused home rooms: {error:#}");
            }
            inner.zones = zones;
            inner.zones_updated_at = Some(now);
            inner.kumo_error = None;
            self.seed_routines(&mut inner);
        }
        for zone in external_changes {
            tracing::info!(
                "home zone {} changed to {} outside OA; paused until changed in the app",
                zone.name,
                zone.mode
            );
            self.log_action(
                &zone,
                &zone.mode,
                reported_setpoint_c(&zone),
                None,
                "kumo",
                "changed in the Kumo app or on the remote",
            );
        }
        Ok(())
    }

    /// One automation pass over every zone.
    /// The zone's decision from its settings in effect now (a warm-up raises
    /// the set temperature), reading and runtime.
    fn decide_zone_now(
        &self,
        serial: &str,
        now: f64,
    ) -> Option<(HomeZone, HomeZoneSettings, HouseDirection, ZoneDecision)> {
        let inner = self.read();
        let direction = inner.direction.unwrap_or(HouseDirection::Heat);
        let zone = inner.zones.iter().find(|zone| zone.serial == serial)?;
        let settings = inner
            .settings
            .zones
            .get(serial)
            .cloned()
            .unwrap_or_default()
            .in_effect(now, direction);
        let sensor = settings
            .sensor_mac
            .as_ref()
            .and_then(|mac| inner.sensors.get(mac));
        let runtime = inner.runtime.get(serial).cloned().unwrap_or_default();
        if inner.settings.paused_by_kumo.contains(serial) {
            let decision = ZoneDecision::Idle(PAUSED_BY_KUMO.to_string());
            return Some((zone.clone(), settings, direction, decision));
        }
        // Monitors are heard from within a minute of a restart: give them
        // that long before handing their rooms to the units' thermostats.
        if settings.sensor_mac.is_some()
            && sensor.is_none()
            && now - self.started_at < self.config.sensor_stale_seconds as f64
        {
            let decision = ZoneDecision::Idle("waiting for the monitor".to_string());
            return Some((zone.clone(), settings, direction, decision));
        }
        let decision = decide_zone(
            zone,
            &settings,
            sensor,
            &runtime,
            &self.config,
            now,
            direction,
        );
        // No unit starts in the house's direction while another still runs
        // the other way: those are stopped first, in the same pass.
        let starts = matches!(
            &decision,
            ZoneDecision::Command { command, .. }
                if command.mode.as_str() == direction.unit_mode()
                    && known_unit_mode(zone, Some(&runtime)) != direction.unit_mode()
        );
        // A room someone set the other way in the Kumo app or on the remote
        // is theirs: the rooms OA runs do not wait on it.
        let opposed = inner.zones.iter().any(|other| {
            other.serial != serial
                && !inner.settings.paused_by_kumo.contains(&other.serial)
                && direction.opposed_by(known_unit_mode(other, inner.runtime.get(&other.serial)))
        });
        let decision = match decision {
            // This room runs the other way too: stop it, so the rooms do not
            // wait on each other forever. It starts once all have stopped.
            ZoneDecision::Command { temp_f, .. }
                if starts
                    && opposed
                    && direction.opposed_by(known_unit_mode(zone, Some(&runtime))) =>
            {
                ZoneDecision::Command {
                    command: HvacModeCommand::new(HvacControlMode::Off, None),
                    action: "stop before the house switches",
                    temp_f,
                }
            }
            _ if starts && opposed => {
                ZoneDecision::Idle("waiting for rooms running the other way to stop".to_string())
            }
            decision => decision,
        };
        Some((zone.clone(), settings, direction, decision))
    }

    /// The rooms' average temperature: each room's fresh monitor reading, else
    /// the unit's own.
    fn average_temp_f(&self, now: f64) -> Option<f64> {
        let inner = self.read();
        let temps: Vec<f64> = inner
            .zones
            .iter()
            .filter_map(|zone| {
                let monitor = inner
                    .settings
                    .zones
                    .get(&zone.serial)
                    .and_then(|settings| settings.sensor_mac.as_ref())
                    .and_then(|mac| inner.sensors.get(mac))
                    .filter(|reading| {
                        now - reading.received_at <= self.config.sensor_stale_seconds as f64
                    })
                    .and_then(|reading| reading.temp_c);
                monitor.or(zone.room_temp_c)
            })
            .map(celsius_to_fahrenheit)
            .collect();
        (!temps.is_empty()).then(|| temps.iter().sum::<f64>() / temps.len() as f64)
    }

    /// Picks the house's direction for this pass.
    fn update_direction(&self) -> HouseDirection {
        let average_f = self.average_temp_f(unix_now());
        let month = Local::now().month();
        let mut inner = self.write();
        let previous = inner.direction;
        let direction = choose_direction(month, average_f, previous);
        if previous != Some(direction) {
            tracing::info!(
                "home: the house now {} (rooms average {:?}F)",
                match direction {
                    HouseDirection::Heat => "heats",
                    HouseDirection::Cool => "cools",
                },
                average_f.map(|f| (f * 10.0).round() / 10.0)
            );
        }
        inner.direction = Some(direction);
        direction
    }

    pub async fn run_automation(&self) {
        let _guard = self.command_lock.lock().await;
        let direction = self.update_direction();
        // Rooms running against the house's direction go first, so they stop
        // before any room starts the new way.
        let serials: Vec<String> = {
            let inner = self.read();
            let mut zones: Vec<&HomeZone> = inner.zones.iter().collect();
            zones.sort_by_key(|zone| {
                !direction.opposed_by(known_unit_mode(zone, inner.runtime.get(&zone.serial)))
            });
            zones.iter().map(|zone| zone.serial.clone()).collect()
        };

        for serial in serials {
            // Decide each zone just before acting on it: a settings change
            // made while an earlier zone's write was in flight must count.
            // A failed write is logged in the zone's status and retried
            // at the next poll.
            let _ = self.run_zone(&serial, "automation").await;
        }
    }

    /// Acts on a room's new mode or set temperature straight away rather than
    /// at the next poll. A change from the app is the household's decision,
    /// so it ends any Kumo-app hold and skips the wait between automated
    /// writes.
    pub async fn apply_zone_now(&self, serial: &str) -> Result<()> {
        self.apply_zone_now_from(serial, "app").await
    }

    /// [`Self::apply_zone_now`] for a change from `source` (`app` or
    /// `schedule`). It also ends a pause after a Kumo-side change.
    async fn apply_zone_now_from(&self, serial: &str, source: &str) -> Result<()> {
        let _guard = self.command_lock.lock().await;
        let zone = self
            .zone(serial)
            .ok_or_else(|| anyhow!("unknown home zone {serial}"))?;
        let mode = {
            let mut inner = self.write();
            let runtime = inner.runtime.entry(serial.to_string()).or_default();
            runtime.manual_hold_until = None;
            runtime.last_command_at = None;
            self.unpause(&mut inner, serial);
            inner
                .settings
                .zones
                .get(serial)
                .map(|settings| settings.mode)
                .unwrap_or_default()
        };
        if mode != ZoneMode::Off {
            if self.read().direction.is_none() {
                self.update_direction();
            }
            return self.run_zone(serial, source).await;
        }
        if zone.mode != "off" && source == "schedule" && !self.config.active_control_enabled {
            self.set_status(serial, "would set to off (home control is off)".to_string());
            return Ok(());
        }
        if zone.mode != "off" {
            let command = HvacModeCommand::new(HvacControlMode::Off, None);
            self.send(&zone, command).await?;
            self.mark_commanded(serial, command, unix_now(), None);
            self.log_action(&zone, "off", None, None, source, "set to off");
        }
        self.set_status(serial, "off".to_string());
        Ok(())
    }

    /// One zone's decision, acted on. Callers hold `command_lock`. A failed
    /// write is logged in the zone's status and returned.
    async fn run_zone(&self, serial: &str, source: &str) -> Result<()> {
        let now = unix_now();
        let by_unit = self.runs_on_unit_thermostat(serial, now);
        let Some((zone, settings, direction, decision)) = self.decide_zone_now(serial, now) else {
            return Ok(());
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
                    return Ok(());
                }
                let reason = format!("{action} at {temp_f:.1}F");
                match self.send(&zone, command).await {
                    Ok(()) => {
                        self.mark_commanded(&zone.serial, command, now, None);
                        // A room without a fresh monitor hands its set
                        // temperature to the unit; a monitored room's command
                        // carries a backstop setpoint instead, and ends any
                        // handover.
                        {
                            let mut inner = self.write();
                            let runtime = inner.runtime.entry(zone.serial.clone()).or_default();
                            if !by_unit {
                                runtime.applied_setting = None;
                            } else if command.mode.as_str() == direction.unit_mode() {
                                runtime.applied_setting =
                                    Some((direction.zone_mode(), settings.target_temp_f));
                            }
                        }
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
                        return Err(error);
                    }
                }
            }
        }
        Ok(())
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
        self.mark_commanded(serial, command, now, Some(now + self.manual_hold_seconds()));
        self.unpause(&mut self.write(), serial);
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
        self.unpause(&mut inner, serial);
        Ok(())
    }

    /// Ends a pause after a Kumo-side change, saving it.
    fn unpause(&self, inner: &mut HomeInner, serial: &str) {
        if inner.settings.paused_by_kumo.remove(serial)
            && let Err(error) =
                db::set_setting(&self.database_path, HOME_SETTINGS_KEY, &inner.settings)
        {
            tracing::warn!("failed to save paused home rooms: {error:#}");
        }
    }

    /// Whether the room's set temperature is the unit's to hold: it has no
    /// monitor, or its monitor is offline.
    fn runs_on_unit_thermostat(&self, serial: &str, now: f64) -> bool {
        let inner = self.read();
        match inner
            .settings
            .zones
            .get(serial)
            .and_then(|settings| settings.sensor_mac.as_ref())
        {
            None => true,
            Some(mac) => fresh_temp_c(inner.sensors.get(mac), &self.config, now).is_none(),
        }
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
        let pairing_changed = sensor_mac
            .as_ref()
            .is_some_and(|mac| *mac != settings.sensor_mac);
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
        if settings.mode == ZoneMode::Off {
            if update.warm_up == Some(true) {
                bail!("turn the room on to warm it up");
            }
            settings.warm_up_started_at = None;
        }
        match update.warm_up {
            Some(true) => {
                let now = unix_now();
                let direction = inner.direction.unwrap_or(HouseDirection::Heat);
                if direction == HouseDirection::Cool {
                    bail!("the house is cooling");
                }
                if settings.warm_up(now, direction).is_none() {
                    settings.warm_up_started_at = Some(now);
                }
            }
            Some(false) => settings.warm_up_started_at = None,
            None => {}
        }
        settings.validate()?;

        let mut next = inner.settings.clone();
        let mut repaired = Vec::new();
        if pairing_changed {
            repaired.push(serial.to_string());
        }
        if let Some(mac) = settings.sensor_mac.clone() {
            // A monitor drives one zone at most.
            for (other_serial, other) in next.zones.iter_mut() {
                if other_serial != serial && other.sensor_mac.as_deref() == Some(mac.as_str()) {
                    other.sensor_mac = None;
                    repaired.push(other_serial.clone());
                }
            }
        }
        next.zones.insert(serial.to_string(), settings.clone());
        db::set_setting(&self.database_path, HOME_SETTINGS_KEY, &next)?;
        inner.settings = next;
        // A room that gains or loses its monitor must hand its set
        // temperature to the unit afresh: whatever the unit holds now came
        // from the other control path.
        for serial in repaired {
            if let Some(runtime) = inner.runtime.get_mut(&serial) {
                runtime.applied_setting = None;
            }
        }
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
        command: HvacModeCommand,
        now: f64,
        hold_until: Option<f64>,
    ) {
        let mut inner = self.write();
        let runtime = inner.runtime.entry(serial.to_string()).or_default();
        runtime.expected_mode = Some(command.mode.as_str().to_string());
        runtime.expected_setpoint_c = match command.mode {
            HvacControlMode::Heat | HvacControlMode::Cool => command.setpoint_c,
            HvacControlMode::Auto | HvacControlMode::Off => None,
        };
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
const LOCK_CONFIRM_INTERVAL_SECONDS: u64 = 5;
/// How long the lock gets to report a state OA commanded.
const LOCK_REPORT_SECONDS: f64 = 60.0;
const PLUG_CONFIRM_DELAY_SECONDS: u64 = 5;

fn plugs_client(config: &HomeConfig) -> Option<Arc<HubspaceClient>> {
    if !config.enabled || !config.hubspace.is_configured() {
        return None;
    }
    match HubspaceClient::new(&config.hubspace) {
        Ok(client) => Some(Arc::new(client)),
        Err(error) => {
            tracing::warn!("smart plugs disabled: {error:#}");
            None
        }
    }
}

/// Polls the smart plugs' state.
pub fn start_plug_poll(home: HomeState) -> Option<JoinHandle<()>> {
    if !home.has_plugs() {
        return None;
    }
    let interval_seconds = home.config.hubspace.poll_interval_seconds.max(15);
    Some(tokio::spawn(async move {
        let mut interval = time::interval(Duration::from_secs(interval_seconds));
        interval.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            home.refresh_plugs().await;
        }
    }))
}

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

/// Before 2024-01-01: a monitor whose clock reset (after a reboot it can
/// stamp samples just after the Unix epoch until it learns the time).
const EARLIEST_SAMPLE_TIME: i64 = 1_704_067_200;

/// When a monitor's sample was measured. A batch upload's sample can be many
/// minutes old, so staleness is judged from the sample's own time, not when
/// it arrived; but a sample from an unset clock is dated by its arrival, or
/// the monitor would look offline while it reports every minute.
fn sample_time(sample_timestamp: Option<i64>, now: f64) -> f64 {
    match sample_timestamp {
        Some(timestamp) if timestamp >= EARLIEST_SAMPLE_TIME => (timestamp as f64).min(now),
        _ => now,
    }
}

/// Fetches today's pollen every `home.pollen.refresh_minutes`.
pub fn start_pollen_poll(home: HomeState) -> Option<JoinHandle<()>> {
    if !home.pollen_enabled() {
        return None;
    }
    let interval_seconds = home.config.pollen.refresh_minutes.max(30) * 60;
    Some(tokio::spawn(async move {
        let mut interval = time::interval(Duration::from_secs(interval_seconds));
        interval.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            home.refresh_pollen().await;
        }
    }))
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

/// Runs `home.schedules` at their times of day. A time missed while the
/// server was down is not caught up.
pub fn start_home_schedules(home: HomeState) -> Option<JoinHandle<()>> {
    if !home.enabled() {
        return None;
    }
    Some(tokio::spawn(async move {
        let start = Local::now();
        let (mut last, mut last_day) = (minutes_of_day(&start), start.date_naive());
        let mut interval = time::interval(Duration::from_secs(20));
        loop {
            interval.tick().await;
            let clock = Local::now();
            let (now, day) = (minutes_of_day(&clock), clock.date_naive());
            if !clock_advanced(last, now, day != last_day) {
                continue;
            }
            let routines = home.active_routines(day);
            let times: Vec<&str> = routines.iter().map(|routine| routine.at.as_str()).collect();
            for index in due_schedules(&times, last, now) {
                home.run_routine(&routines[index]).await;
            }
            (last, last_day) = (now, day);
        }
    }))
}

/// Whether the local clock moved on from minute `last` to `now`. The clock
/// going back an hour in autumn is not midnight: the runner waits for it to
/// pass the last minute seen, so nothing runs twice or out of turn.
fn clock_advanced(last: u32, now: u32, new_day: bool) -> bool {
    now > last || (now < last && new_day)
}

/// Indexes of the times (`HH:MM`) after `last` and at or before `now`, both
/// minutes past midnight, earliest first; across midnight when `now` is less
/// than `last` (the caller passes that only on a new day).
fn due_schedules(times: &[&str], last: u32, now: u32) -> Vec<usize> {
    let mut due: Vec<(u32, usize)> = times
        .iter()
        .enumerate()
        .filter_map(|(index, time)| {
            let at = parse_clock(time)?;
            let due = if last <= now {
                at > last && at <= now
            } else {
                at > last || at <= now
            };
            // Minutes since `last`, so a run across midnight stays in order.
            due.then_some(((at + 1440 - last) % 1440, index))
        })
        .collect();
    due.sort();
    due.into_iter().map(|(_, index)| index).collect()
}

/// Whether a routines pause holds on `today`: it ends at the start of its end
/// date, if it has one.
fn pause_in_effect(paused: bool, until: Option<&str>, today: chrono::NaiveDate) -> bool {
    paused
        && until
            .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
            .is_none_or(|until| today < until)
}

/// Routines in time order.
fn sorted_routines(mut routines: Vec<HomeRoutine>) -> Vec<HomeRoutine> {
    routines.sort_by_key(|routine| parse_clock(&routine.at).unwrap_or(u32::MAX));
    routines
}

/// Checks routines from the app and gives new ones an id: a valid time, at
/// least one known room, each room once, set temperatures in range.
fn checked_routines(
    routines: Vec<HomeRoutine>,
    serials: &HashSet<String>,
    now: f64,
) -> Result<Vec<HomeRoutine>> {
    if routines.len() > MAX_ROUTINES {
        bail!("at most {MAX_ROUTINES} routines");
    }
    let mut ids = HashSet::new();
    let mut checked = Vec::new();
    for (index, mut routine) in routines.into_iter().enumerate() {
        let Some(at) = parse_clock(&routine.at) else {
            bail!("routine time {:?} is not HH:MM", routine.at);
        };
        routine.at = format!("{:02}:{:02}", at / 60, at % 60);
        if routine.rooms.is_empty() {
            bail!("the {} routine sets no rooms", routine.at);
        }
        let mut seen = HashSet::new();
        for room in &routine.rooms {
            if !serials.contains(&room.serial) {
                bail!("the {} routine names an unknown room", routine.at);
            }
            if !seen.insert(room.serial.clone()) {
                bail!("the {} routine sets a room twice", routine.at);
            }
            if let Some(target) = room.target_temp_f
                && !(MIN_TARGET_TEMP_F..=MAX_TARGET_TEMP_F).contains(&target)
            {
                bail!(
                    "set temperature must be between {MIN_TARGET_TEMP_F} and {MAX_TARGET_TEMP_F} F"
                );
            }
        }
        let plain = !routine.id.is_empty()
            && routine.id.len() <= 32
            && routine.id.chars().all(|c| c.is_ascii_alphanumeric());
        if !plain || ids.contains(&routine.id) {
            routine.id = format!("r{}x{index}", (now * 1000.0) as u64);
        }
        ids.insert(routine.id.clone());
        checked.push(routine);
    }
    Ok(checked)
}

/// The set temperature the unit reports for the mode it is in; none when it
/// is off or in auto.
fn reported_setpoint_c(zone: &HomeZone) -> Option<f64> {
    match zone.mode.as_str() {
        "heat" => zone.heat_setpoint_c,
        "cool" => zone.cool_setpoint_c,
        _ => None,
    }
}

/// Updates the zone's expected mode and set temperature from a fresh report.
/// Returns true when either was changed outside OA: in the Kumo app, by a
/// Kumo routine or on the remote. A report lagging OA's own command does not
/// count.
fn note_reported(runtime: &mut ZoneRuntime, zone: &HomeZone, now: f64) -> bool {
    let reported_setpoint = reported_setpoint_c(zone);
    let Some(expected) = runtime.expected_mode.clone() else {
        runtime.expected_mode = Some(zone.mode.clone());
        runtime.expected_setpoint_c = reported_setpoint;
        return false;
    };
    let setpoint_changed = matches!(
        (runtime.expected_setpoint_c, reported_setpoint),
        (Some(sent), Some(reported)) if (sent - reported).abs() > SETPOINT_TOLERANCE_C
    );
    if expected == zone.mode && !setpoint_changed {
        if runtime.expected_setpoint_c.is_none() {
            runtime.expected_setpoint_c = reported_setpoint;
        }
        return false;
    }
    let settling = runtime
        .last_command_at
        .is_some_and(|at| now - at < COMMAND_SETTLE_SECONDS);
    if settling {
        return false;
    }
    runtime.expected_mode = Some(zone.mode.clone());
    runtime.expected_setpoint_c = reported_setpoint;
    true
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
    direction: HouseDirection,
) -> ZoneDecision {
    let idle = |reason: &str| ZoneDecision::Idle(reason.to_string());
    if settings.mode == ZoneMode::Off {
        return idle("off");
    }
    if settings.sensor_mac.is_none() {
        return decide_thermostat_zone(zone, settings, runtime, config, now, direction, false);
    }
    // Without a fresh temperature OA would be guessing: the unit's own
    // thermostat holds the set temperature until the monitor is back.
    let Some(temp_c) = fresh_temp_c(sensor, config, now) else {
        return decide_thermostat_zone(zone, settings, runtime, config, now, direction, true);
    };
    if !zone.connected {
        return idle("indoor unit is offline");
    }
    if runtime.manual_hold_until.is_some_and(|until| until > now) {
        return idle("holding after a change in the Kumo app");
    }
    // A unit running against the house's direction is not left to finish
    // its wait: the outdoor unit can only go one way.
    if runtime
        .last_command_at
        .is_some_and(|at| now - at < config.min_action_interval_seconds as f64)
        && !direction.opposed_by(&zone.mode)
    {
        return idle("waiting after the last change");
    }

    let temp_f = celsius_to_fahrenheit(temp_c);
    let target_f = settings.target_temp_f as f64;
    let width_f = BAND_HALF_WIDTH_F;
    // The unit ran on its own thermostat while the monitor was offline.
    let handed_over = runtime.applied_setting.is_some();
    let stop = |action: &'static str| ZoneDecision::Command {
        command: HvacModeCommand::new(HvacControlMode::Off, None),
        action,
        temp_f,
    };
    match direction {
        HouseDirection::Heat => {
            let heat_setpoint_c = heat_start_setpoint_c(target_f + width_f);
            let start = |action: &'static str| ZoneDecision::Command {
                command: HvacModeCommand::new(HvacControlMode::Heat, Some(heat_setpoint_c)),
                action,
                temp_f,
            };
            match zone.mode.as_str() {
                "heat" if temp_f >= target_f + width_f => stop("pause heat"),
                "heat" if handed_over => start("take the room back from the unit's thermostat"),
                // The set temperature went up while the unit runs: its own
                // would stop it short.
                "heat"
                    if zone
                        .heat_setpoint_c
                        .is_some_and(|at| at < heat_setpoint_c - SETPOINT_TOLERANCE_C) =>
                {
                    start("raise the unit's set temperature")
                }
                "heat" => idle("heating"),
                _ if temp_f <= target_f - width_f => start("start heat"),
                "off" => idle("in band"),
                // Cool, auto, dry or fan while the house heats, and no
                // Kumo-app hold is left: the house's direction wins.
                _ => stop("stop the unit"),
            }
        }
        HouseDirection::Cool => {
            let cool_setpoint_c = cool_start_setpoint_c(target_f - width_f);
            let start = |action: &'static str| ZoneDecision::Command {
                command: HvacModeCommand::new(HvacControlMode::Cool, Some(cool_setpoint_c)),
                action,
                temp_f,
            };
            match zone.mode.as_str() {
                "cool" if temp_f <= target_f - width_f => stop("stop cool"),
                "cool" if handed_over => start("take the room back from the unit's thermostat"),
                "cool"
                    if zone
                        .cool_setpoint_c
                        .is_some_and(|at| at > cool_setpoint_c + SETPOINT_TOLERANCE_C) =>
                {
                    start("lower the unit's set temperature")
                }
                "cool" => idle("cooling"),
                _ if temp_f >= target_f + width_f => start("start cool"),
                "off" => idle("in band"),
                _ => stop("stop the unit"),
            }
        }
    }
}

/// A room without a monitor: its set temperature goes to the unit's own
/// thermostat, in the house's direction, and OA only keeps the unit in that
/// mode. Never the unit's own auto, which could cool while the house heats.
fn decide_thermostat_zone(
    zone: &HomeZone,
    settings: &HomeZoneSettings,
    runtime: &ZoneRuntime,
    config: &HomeConfig,
    now: f64,
    direction: HouseDirection,
    monitor_offline: bool,
) -> ZoneDecision {
    let idle = |reason: &str| {
        ZoneDecision::Idle(if monitor_offline {
            format!("monitor is offline; {reason}")
        } else {
            reason.to_string()
        })
    };
    if !zone.connected {
        return idle("indoor unit is offline");
    }
    if runtime.manual_hold_until.is_some_and(|until| until > now) {
        return idle("holding after a change in the Kumo app");
    }
    let target_f = settings.target_temp_f;
    let target_c = round_half_degree(fahrenheit_to_celsius(target_f as f64));
    if settings.mode == ZoneMode::Off {
        return idle("off");
    }
    let (command, wanted_mode) = match direction {
        HouseDirection::Heat => (
            HvacModeCommand::new(HvacControlMode::Heat, Some(target_c)),
            "heat",
        ),
        HouseDirection::Cool => (
            HvacModeCommand::new(HvacControlMode::Cool, Some(target_c)),
            "cool",
        ),
    };
    let unit_matches = zone.mode == wanted_mode;
    if unit_matches && runtime.applied_setting == Some((direction.zone_mode(), target_f)) {
        return idle(&format!("the unit holds {target_f}F"));
    }
    if !unit_matches
        && !direction.opposed_by(&zone.mode)
        && runtime
            .last_command_at
            .is_some_and(|at| now - at < config.min_action_interval_seconds as f64)
    {
        return idle("waiting after the last change");
    }
    ZoneDecision::Command {
        command,
        action: match (monitor_offline, unit_matches) {
            (false, true) => "set the unit's thermostat",
            (false, false) => "hand the room to the unit's thermostat",
            (true, _) => "monitor offline: hand the room to the unit's thermostat",
        },
        temp_f: zone
            .room_temp_c
            .map(celsius_to_fahrenheit)
            .unwrap_or(target_f as f64),
    }
}

/// The monitor's temperature, if it has one and was heard from recently.
fn fresh_temp_c(sensor: Option<&HomeSensorReading>, config: &HomeConfig, now: f64) -> Option<f64> {
    sensor
        .filter(|sensor| now - sensor.received_at <= config.sensor_stale_seconds as f64)
        .and_then(|sensor| sensor.temp_c)
}

/// The unit's own setpoint is only a backstop: it must sit above the point
/// where OA stops heating, or the unit would stop before the room got there.
/// It does not carry over a higher one the unit had, such as a warm-up's:
/// that would let the room overheat whenever OA cannot reach the unit.
fn heat_start_setpoint_c(stop_at_f: f64) -> f64 {
    round_half_degree((fahrenheit_to_celsius(stop_at_f) + 1.0).clamp(16.0, 28.0))
}

fn cool_start_setpoint_c(stop_at_f: f64) -> f64 {
    round_half_degree((fahrenheit_to_celsius(stop_at_f) - 1.0).clamp(17.0, 30.0))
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

/// A stored local `YYYY-MM-DD HH:MM:SS` as unix seconds.
fn local_timestamp(value: &str) -> Option<f64> {
    let naive = chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S").ok()?;
    naive
        .and_local_timezone(Local)
        .earliest()
        .map(|at| at.timestamp() as f64)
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
            // A running unit has the setpoint OA starts it with.
            heat_setpoint_c: Some(if mode == "heat" { 28.0 } else { 16.0 }),
            cool_setpoint_c: Some(if mode == "cool" { 17.0 } else { 29.5 }),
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

    /// The house heats unless the room is set to cool, so the old per-room
    /// tests read as before.
    fn direction_for(settings: &HomeZoneSettings) -> HouseDirection {
        if settings.mode == ZoneMode::Cool {
            HouseDirection::Cool
        } else {
            HouseDirection::Heat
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
            direction_for(settings),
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
    fn a_room_follows_the_house_direction_whatever_it_is_set_to() {
        // Set to 67F and reading 71.4F while the house heats: leave it
        // alone, never cool it.
        for mode in [ZoneMode::Auto, ZoneMode::Heat, ZoneMode::Cool] {
            let settings = HomeZoneSettings {
                mode,
                target_temp_f: 67,
                ..enabled_settings()
            };
            let decision = decide_zone(
                &zone("off"),
                &settings,
                Some(&reading_f(71.4)),
                &ZoneRuntime::default(),
                &HomeConfig::default(),
                NOW,
                HouseDirection::Heat,
            );
            assert!(
                matches!(decision, ZoneDecision::Idle(_)),
                "{mode:?}: {decision:?}"
            );
        }
        // A unit left cooling while the house heats is stopped.
        let settings = HomeZoneSettings {
            mode: ZoneMode::Auto,
            ..enabled_settings()
        };
        let decision = decide_zone(
            &zone("cool"),
            &settings,
            Some(&reading_f(70.0)),
            &ZoneRuntime::default(),
            &HomeConfig::default(),
            NOW,
            HouseDirection::Heat,
        );
        assert_eq!(commanded_mode(&decision), Some(HvacControlMode::Off));
        // And when the house cools, the same room cools above its band.
        let decision = decide_zone(
            &zone("off"),
            &settings,
            Some(&reading_f(72.0)),
            &ZoneRuntime::default(),
            &HomeConfig::default(),
            NOW,
            HouseDirection::Cool,
        );
        assert_eq!(commanded_mode(&decision), Some(HvacControlMode::Cool));
    }

    #[test]
    fn the_house_heats_in_winter_cools_in_summer_and_goes_by_feel_between() {
        use HouseDirection::{Cool, Heat};
        assert_eq!(choose_direction(12, Some(71.0), None), Heat);
        assert_eq!(choose_direction(12, Some(84.0), Some(Heat)), Cool);
        assert_eq!(choose_direction(8, Some(71.0), None), Cool);
        assert_eq!(choose_direction(8, Some(65.0), Some(Cool)), Heat);
        // April: nearer cold than hot heats; a switch needs 2F past 75F.
        assert_eq!(choose_direction(4, Some(71.0), None), Heat);
        assert_eq!(choose_direction(4, Some(76.0), Some(Heat)), Heat);
        assert_eq!(choose_direction(4, Some(77.5), Some(Heat)), Cool);
        assert_eq!(choose_direction(4, Some(74.0), Some(Cool)), Cool);
        assert_eq!(choose_direction(4, Some(72.5), Some(Cool)), Heat);
        // No readings: keep going, else the season's way.
        assert_eq!(choose_direction(1, None, Some(Cool)), Cool);
        assert_eq!(choose_direction(7, None, None), Cool);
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
            direction_for(&settings),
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
        // On (auto) heats with the house: never the unit's own auto.
        match thermostat("off", ZoneMode::Auto, &runtime) {
            ZoneDecision::Command { command, .. } => {
                assert_eq!(command.mode, HvacControlMode::Heat);
                assert_eq!(command.setpoint_c, Some(20.0));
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
    fn automation_stays_idle_when_off() {
        let settings = HomeZoneSettings {
            mode: ZoneMode::Off,
            ..enabled_settings()
        };
        assert_eq!(
            decide("off", 60.0, &settings),
            ZoneDecision::Idle("off".into())
        );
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
            HouseDirection::Heat,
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
            HouseDirection::Heat,
        );
        assert_eq!(commanded_mode(&decision), None);
    }

    #[test]
    fn a_unit_running_against_the_house_is_stopped_despite_the_wait() {
        let settings = enabled_settings();
        let recent = ZoneRuntime {
            last_command_at: Some(NOW - 60.0),
            ..ZoneRuntime::default()
        };
        // Cooling a minute ago, and now the house heats: stop it.
        let decision = decide_zone(
            &zone("cool"),
            &settings,
            Some(&reading_f(70.0)),
            &recent,
            &HomeConfig::default(),
            NOW,
            HouseDirection::Heat,
        );
        assert_eq!(commanded_mode(&decision), Some(HvacControlMode::Off));
        // A room without a monitor switches over at once too.
        let thermostat = HomeZoneSettings {
            sensor_mac: None,
            ..settings
        };
        let decision = decide_zone(
            &zone("cool"),
            &thermostat,
            None,
            &recent,
            &HomeConfig::default(),
            NOW,
            HouseDirection::Heat,
        );
        assert_eq!(commanded_mode(&decision), Some(HvacControlMode::Heat));
        // A Kumo-app hold is still respected.
        let held = ZoneRuntime {
            manual_hold_until: Some(NOW + 60.0),
            ..recent
        };
        let decision = decide_zone(
            &zone("cool"),
            &settings,
            Some(&reading_f(70.0)),
            &held,
            &HomeConfig::default(),
            NOW,
            HouseDirection::Heat,
        );
        assert_eq!(commanded_mode(&decision), None);
    }

    #[test]
    fn no_room_starts_the_new_way_while_another_runs_the_old_way() {
        let mut cold = zone("off");
        cold.serial = "COLD".into();
        let mut cooling = zone("cool");
        cooling.serial = "COOLING".into();
        let (home, _dir) = test_home(vec![cold, cooling], &[]);
        let thermostat = HomeZoneSettings {
            sensor_mac: None,
            ..enabled_settings()
        };
        {
            let mut inner = home.write();
            inner.direction = Some(HouseDirection::Heat);
            inner
                .settings
                .zones
                .insert("COLD".into(), thermostat.clone());
            // The cooling room is held from the Kumo app, so it keeps cooling.
            inner
                .runtime
                .entry("COOLING".into())
                .or_default()
                .manual_hold_until = Some(unix_now() + 600.0);
        }
        let (_, _, _, decision) = home.decide_zone_now("COLD", unix_now()).unwrap();
        assert_eq!(
            decision,
            ZoneDecision::Idle("waiting for rooms running the other way to stop".into())
        );

        // Once OA has stopped it, the cold room starts.
        home.write()
            .runtime
            .get_mut("COOLING")
            .unwrap()
            .expected_mode = Some("off".into());
        let (_, _, _, decision) = home.decide_zone_now("COLD", unix_now()).unwrap();
        assert_eq!(commanded_mode(&decision), Some(HvacControlMode::Heat));
    }

    #[test]
    fn rooms_all_running_the_old_way_stop_rather_than_wait_on_each_other() {
        let mut a = zone("cool");
        a.serial = "A".into();
        let mut b = zone("cool");
        b.serial = "B".into();
        let (home, _dir) = test_home(vec![a, b], &[]);
        let thermostat = HomeZoneSettings {
            sensor_mac: None,
            ..enabled_settings()
        };
        {
            let mut inner = home.write();
            inner.direction = Some(HouseDirection::Heat);
            inner.settings.zones.insert("A".into(), thermostat.clone());
            inner.settings.zones.insert("B".into(), thermostat);
        }
        for serial in ["A", "B"] {
            let (_, _, _, decision) = home.decide_zone_now(serial, unix_now()).unwrap();
            assert_eq!(commanded_mode(&decision), Some(HvacControlMode::Off));
        }
        // With B stopped, A (still cooling) switches straight to heat.
        home.write()
            .runtime
            .entry("B".into())
            .or_default()
            .expected_mode = Some("off".into());
        let (_, _, _, decision) = home.decide_zone_now("A", unix_now()).unwrap();
        assert_eq!(commanded_mode(&decision), Some(HvacControlMode::Heat));
    }

    fn reported(mode: &str, heat_setpoint_c: Option<f64>) -> HomeZone {
        HomeZone {
            heat_setpoint_c,
            ..zone(mode)
        }
    }

    #[test]
    fn a_mode_changed_outside_oa_is_noticed() {
        let mut runtime = ZoneRuntime::default();
        assert!(!note_reported(&mut runtime, &zone("off"), NOW));
        assert!(!note_reported(&mut runtime, &zone("off"), NOW + 60.0));
        assert!(note_reported(&mut runtime, &zone("heat"), NOW + 120.0));
        assert_eq!(runtime.expected_mode.as_deref(), Some("heat"));
        // Noticed once, not at every poll after.
        assert!(!note_reported(&mut runtime, &zone("heat"), NOW + 180.0));
    }

    #[test]
    fn a_set_temperature_changed_outside_oa_is_noticed() {
        // OA started heat at 22.0 C.
        let mut runtime = ZoneRuntime {
            expected_mode: Some("heat".into()),
            expected_setpoint_c: Some(22.0),
            last_command_at: Some(NOW),
            ..ZoneRuntime::default()
        };
        // Kumo still reporting the old set temperature: not a change.
        assert!(!note_reported(
            &mut runtime,
            &reported("heat", Some(16.0)),
            NOW + 60.0
        ));
        assert!(!note_reported(
            &mut runtime,
            &reported("heat", Some(22.0)),
            NOW + 120.0
        ));
        // A degree F down on the remote, after the command settled.
        assert!(note_reported(
            &mut runtime,
            &reported("heat", Some(21.5)),
            NOW + 600.0
        ));
        assert_eq!(runtime.expected_setpoint_c, Some(21.5));
        // An idle unit's set temperatures are not watched.
        let mut off = ZoneRuntime {
            expected_mode: Some("off".into()),
            ..ZoneRuntime::default()
        };
        assert!(!note_reported(&mut off, &reported("off", Some(16.0)), NOW));
        assert!(!note_reported(
            &mut off,
            &reported("off", Some(25.0)),
            NOW + 60.0
        ));
    }

    #[test]
    fn a_report_lagging_our_own_command_is_not_a_change_by_hand() {
        let mut runtime = ZoneRuntime {
            expected_mode: Some("heat".to_string()),
            last_command_at: Some(NOW),
            ..ZoneRuntime::default()
        };
        assert!(!note_reported(&mut runtime, &zone("off"), NOW + 60.0));
        // Past the settle window the old mode counts as a change by hand.
        assert!(note_reported(&mut runtime, &zone("off"), NOW + 600.0));
    }

    #[test]
    fn a_room_whose_monitor_is_offline_goes_to_the_unit_thermostat_and_comes_back() {
        let settings = enabled_settings();
        let mut stale = reading_f(60.0);
        stale.received_at = NOW - 3_600.0;
        // Heating against its backstop when the monitor went quiet: the unit
        // gets the set temperature (70F) instead.
        let mut unit = zone("heat");
        unit.heat_setpoint_c = Some(23.0);
        let decision = decide_zone(
            &unit,
            &settings,
            Some(&stale),
            &ZoneRuntime::default(),
            &HomeConfig::default(),
            NOW,
            HouseDirection::Heat,
        );
        match decision {
            ZoneDecision::Command {
                command, action, ..
            } => {
                assert_eq!(command.mode, HvacControlMode::Heat);
                assert_eq!(command.setpoint_c, Some(21.0));
                assert!(action.starts_with("monitor offline"), "{action}");
            }
            other => panic!("expected a command, got {other:?}"),
        }
        // A room never heard from at all is handed over too.
        assert_eq!(
            commanded_mode(&decide_zone(
                &zone("off"),
                &settings,
                None,
                &ZoneRuntime::default(),
                &HomeConfig::default(),
                NOW,
                HouseDirection::Heat,
            )),
            Some(HvacControlMode::Heat)
        );
        // Handed over, the unit holds it.
        let handed = ZoneRuntime {
            applied_setting: Some((ZoneMode::Heat, 70)),
            ..ZoneRuntime::default()
        };
        assert!(matches!(
            decide_zone(
                &zone("heat"),
                &settings,
                Some(&stale),
                &handed,
                &HomeConfig::default(),
                NOW,
                HouseDirection::Heat,
            ),
            ZoneDecision::Idle(reason) if reason.starts_with("monitor is offline")
        ));
        // Monitor back and the room below its stop point: OA takes it back
        // with its backstop setpoint.
        match decide_zone(
            &zone("heat"),
            &settings,
            Some(&reading_f(69.0)),
            &handed,
            &HomeConfig::default(),
            NOW,
            HouseDirection::Heat,
        ) {
            ZoneDecision::Command {
                command, action, ..
            } => {
                assert_eq!(command.mode, HvacControlMode::Heat);
                assert!(command.setpoint_c.unwrap() > 22.0);
                assert_eq!(action, "take the room back from the unit's thermostat");
            }
            other => panic!("expected a command, got {other:?}"),
        }
        // Past its stop point: stop.
        assert_eq!(
            commanded_mode(&decide_zone(
                &zone("heat"),
                &settings,
                Some(&reading_f(72.0)),
                &handed,
                &HomeConfig::default(),
                NOW,
                HouseDirection::Heat,
            )),
            Some(HvacControlMode::Off)
        );
    }

    #[test]
    fn schedules_fire_once_as_their_minute_passes() {
        let schedules = ["06:00", "22:30", "00:00", "bad"];
        assert_eq!(due_schedules(&schedules, 359, 360), vec![0]);
        assert!(due_schedules(&schedules, 360, 361).is_empty());
        // A late tick still catches it.
        assert_eq!(due_schedules(&schedules, 1349, 1352), vec![1]);
        // Across midnight.
        assert_eq!(due_schedules(&schedules, 1439, 0), vec![2]);
        assert_eq!(due_schedules(&schedules, 1438, 1), vec![2]);
        // Several due at once run earliest first, across midnight too.
        assert_eq!(due_schedules(&["00:00", "23:59"], 1438, 1), vec![1, 0]);
        assert_eq!(due_schedules(&["22:30", "06:00"], 0, 1439), vec![1, 0]);
        // Midnight moves the clock on; the autumn clock change does not.
        assert!(clock_advanced(1439, 0, true));
        assert!(!clock_advanced(119, 60, false));
        assert!(!clock_advanced(360, 360, false));
        assert!(clock_advanced(119, 180, false));
    }

    fn routine(id: &str, at: &str, rooms: &[(&str, ZoneMode, Option<i64>)]) -> HomeRoutine {
        HomeRoutine {
            id: id.into(),
            at: at.into(),
            enabled: true,
            rooms: rooms
                .iter()
                .map(|(serial, mode, target_temp_f)| HomeRoutineRoom {
                    serial: (*serial).into(),
                    mode: *mode,
                    target_temp_f: *target_temp_f,
                    warm_up: false,
                })
                .collect(),
        }
    }

    #[test]
    fn routines_from_the_app_are_checked() {
        let serials: HashSet<String> = ["A".to_string(), "B".to_string()].into();
        let checked = checked_routines(
            vec![
                routine("", "6:00", &[("A", ZoneMode::Auto, Some(70))]),
                routine(
                    "keep",
                    "22:30",
                    &[("A", ZoneMode::Off, None), ("B", ZoneMode::Off, None)],
                ),
                routine("keep", "23:30", &[("B", ZoneMode::Off, None)]),
            ],
            &serials,
            NOW,
        )
        .unwrap();
        assert_eq!(checked[0].at, "06:00");
        assert!(!checked[0].id.is_empty());
        assert_eq!(checked[1].id, "keep");
        // A repeated id gets a new one.
        assert_ne!(checked[2].id, "keep");

        let bad = |r: HomeRoutine| checked_routines(vec![r], &serials, NOW).is_err();
        assert!(bad(routine("", "25:00", &[("A", ZoneMode::Off, None)])));
        assert!(bad(routine("", "06:00", &[])));
        assert!(bad(routine("", "06:00", &[("Z", ZoneMode::Off, None)])));
        assert!(bad(routine(
            "",
            "06:00",
            &[("A", ZoneMode::Off, None), ("A", ZoneMode::Auto, None)]
        )));
        assert!(bad(routine(
            "",
            "06:00",
            &[("A", ZoneMode::Auto, Some(99))]
        )));
    }

    #[test]
    fn a_routines_pause_holds_until_its_end_date() {
        let day = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        assert!(!pause_in_effect(false, None, day(10)));
        assert!(pause_in_effect(true, None, day(10)));
        assert!(pause_in_effect(true, Some("2026-12-20"), day(19)));
        assert!(!pause_in_effect(true, Some("2026-12-20"), day(20)));

        let mut den = zone("off");
        den.serial = "A".into();
        let (home, _dir) = test_home(vec![den], &[]);
        home.save_routines(vec![routine("", "06:00", &[("A", ZoneMode::Off, None)])])
            .unwrap();
        let today = Local::now().date_naive();
        assert_eq!(home.active_routines(today).len(), 1);
        assert!(home.pause_routines(true, Some(today.to_string())).is_err());
        let tomorrow = today.succ_opt().unwrap();
        home.pause_routines(true, Some(tomorrow.to_string()))
            .unwrap();
        assert!(home.active_routines(today).is_empty());
        // On the end date the routines run again and the pause is cleared.
        assert_eq!(home.active_routines(tomorrow).len(), 1);
        let snapshot = home.snapshot();
        assert!(!snapshot.routines_paused);
        assert_eq!(snapshot.routines_paused_until, None);
        // Resuming by hand drops any end date.
        home.pause_routines(true, None).unwrap();
        assert!(home.active_routines(tomorrow).is_empty());
        home.pause_routines(false, Some(tomorrow.to_string()))
            .unwrap();
        assert_eq!(home.snapshot().routines_paused_until, None);
    }

    #[test]
    fn config_schedules_seed_the_saved_routines_once() {
        let mut den = zone("off");
        den.serial = "A".into();
        den.name = "Den".into();
        let (mut home, _dir) = test_home(vec![den], &[]);
        let mut config = (*home.config).clone();
        config.schedules = vec![crate::config::HomeScheduleConfig {
            at: "06:00".into(),
            rooms: vec![
                HomeSceneRoomConfig {
                    name: "den".into(),
                    mode: "auto".into(),
                    target_temp_f: Some(70),
                    warm_up: false,
                },
                HomeSceneRoomConfig {
                    name: "Attic".into(),
                    mode: "off".into(),
                    target_temp_f: None,
                    warm_up: false,
                },
            ],
        }];
        // Unusable schedules are skipped one by one, not all together.
        let attic_only = crate::config::HomeScheduleConfig {
            at: "07:00".into(),
            rooms: vec![HomeSceneRoomConfig {
                name: "Attic".into(),
                mode: "off".into(),
                target_temp_f: None,
                warm_up: false,
            }],
        };
        let bad_time = crate::config::HomeScheduleConfig {
            at: "7am".into(),
            ..config.schedules[0].clone()
        };
        config.schedules.extend([attic_only, bad_time]);
        home.config = Arc::new(config);
        home.seed_routines(&mut home.write());
        let routines = home.snapshot().routines;
        assert_eq!(routines.len(), 1);
        assert_eq!(routines[0].rooms.len(), 1, "unknown rooms are skipped");
        assert_eq!(routines[0].rooms[0].serial, "A");
        // Edited in the app, the config does not come back.
        home.save_routines(Vec::new()).unwrap();
        home.seed_routines(&mut home.write());
        assert!(home.snapshot().routines.is_empty());
        let saved: HomeSettings = db::get_setting(&home.database_path, HOME_SETTINGS_KEY)
            .unwrap()
            .unwrap();
        assert_eq!(saved.routines, Some(Vec::new()));
    }

    #[test]
    fn a_room_paused_by_a_kumo_change_waits_for_the_app() {
        let mut a = zone("off");
        a.serial = "A".into();
        let mut b = zone("cool");
        b.serial = "B".into();
        let (home, _dir) = test_home(vec![a, b], &[]);
        let thermostat = HomeZoneSettings {
            sensor_mac: None,
            ..enabled_settings()
        };
        {
            let mut inner = home.write();
            inner.direction = Some(HouseDirection::Heat);
            inner.settings.zones.insert("A".into(), thermostat.clone());
            inner.settings.zones.insert("B".into(), thermostat);
            inner.settings.paused_by_kumo.insert("B".into());
        }
        // B was set to cool on the remote: OA leaves it, and A does not wait
        // on it.
        let (_, _, _, decision) = home.decide_zone_now("B", unix_now()).unwrap();
        assert_eq!(decision, ZoneDecision::Idle(PAUSED_BY_KUMO.into()));
        let (_, _, _, decision) = home.decide_zone_now("A", unix_now()).unwrap();
        assert_eq!(commanded_mode(&decision), Some(HvacControlMode::Heat));
        // A change from the app ends the pause.
        home.resume_automation("B").unwrap();
        assert!(home.read().settings.paused_by_kumo.is_empty());
        let (_, _, _, decision) = home.decide_zone_now("B", unix_now()).unwrap();
        assert!(commanded_mode(&decision).is_some());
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

    fn test_home(zones: Vec<HomeZone>, sensors: &[&str]) -> (HomeState, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("temp dir");
        let database_path = dir.path().join("test.db");
        db::migrate_database(&database_path).expect("migrate");
        let config = HomeConfig {
            enabled: true,
            sensors: sensors
                .iter()
                .map(|mac| crate::config::HomeSensorConfig {
                    mac: mac.to_string(),
                    name: None,
                })
                .collect(),
            ..HomeConfig::default()
        };
        let home = HomeState {
            inner: Arc::new(RwLock::new(HomeInner {
                zones,
                ..HomeInner::default()
            })),
            config: Arc::new(config),
            mitsubishi: Arc::new(MitsubishiConfig::default()),
            database_path,
            command_lock: Arc::new(AsyncMutex::new(())),
            door_lock: None,
            plugs: None,
            garage: None,
            door_lock_commands: Arc::new(AsyncMutex::new(())),
            started_at: 0.0,
        };
        (home, dir)
    }

    #[test]
    fn pairing_a_monitor_forgets_what_the_unit_thermostat_was_given() {
        let mut a = zone("heat");
        a.serial = "A".into();
        let mut b = zone("heat");
        b.serial = "B".into();
        let (home, _dir) = test_home(vec![a, b], &["AABBCCDDEEFF"]);
        let pair = || HomeZoneSettingsUpdate {
            sensor_mac: Some("AABBCCDDEEFF".into()),
            ..HomeZoneSettingsUpdate::default()
        };
        home.update_zone_settings("A", pair()).unwrap();
        for serial in ["A", "B"] {
            home.write()
                .runtime
                .entry(serial.to_string())
                .or_default()
                .applied_setting = Some((ZoneMode::Heat, 68));
        }
        // Moving the monitor to B unpairs A: both must hand over afresh.
        home.update_zone_settings("B", pair()).unwrap();
        let inner = home.read();
        assert_eq!(inner.runtime["A"].applied_setting, None);
        assert_eq!(inner.runtime["B"].applied_setting, None);
        drop(inner);

        // A set temperature change alone keeps the record; the setting itself
        // differs, which is what triggers a new handoff.
        home.write().runtime.get_mut("A").unwrap().applied_setting = Some((ZoneMode::Heat, 68));
        let update = HomeZoneSettingsUpdate {
            target_temp_f: Some(70),
            ..HomeZoneSettingsUpdate::default()
        };
        home.update_zone_settings("A", update).unwrap();
        assert_eq!(
            home.read().runtime["A"].applied_setting,
            Some((ZoneMode::Heat, 68))
        );
    }

    #[test]
    fn scenes_and_hearts_show_in_the_snapshot() {
        let (mut home, _dir) = test_home(vec![zone("off")], &[]);
        let mut config = (*home.config).clone();
        config.scenes = vec![crate::config::HomeSceneConfig {
            id: "goodnight".into(),
            name: "Goodnight".into(),
            lock_door: true,
            nightlight: true,
            rooms: Vec::new(),
        }];
        home.config = Arc::new(config);
        assert!(home.snapshot().hearts.is_none());
        let hearts = home.send_hearts();
        let snapshot = home.snapshot();
        assert_eq!(snapshot.hearts, Some(hearts));
        assert_eq!(snapshot.scenes.len(), 1);
        assert_eq!(snapshot.scenes[0].name, "Goodnight");
        assert!(snapshot.scenes[0].nightlight);
    }

    #[test]
    fn groups_list_their_rooms_in_app_order() {
        let mut a = zone("off");
        a.name = "Living room".into();
        a.serial = "A".into();
        let mut b = zone("off");
        b.name = "Guest room".into();
        b.serial = "B".into();
        let (mut home, _dir) = test_home(vec![a, b], &[]);
        let mut config = (*home.config).clone();
        config.zone_order = vec!["guest room".into()];
        let group = |id: &str, rooms: &[&str]| crate::config::HomeGroupConfig {
            id: id.into(),
            name: String::new(),
            rooms: rooms.iter().map(|room| room.to_string()).collect(),
            hours: String::new(),
        };
        config.groups = vec![
            group("all", &[]),
            group("living", &["LIVING ROOM"]),
            group("missing", &["Attic"]),
        ];
        home.config = Arc::new(config);
        let groups = home.snapshot().groups;
        assert_eq!(groups.len(), 2, "a group with no known room is left out");
        assert_eq!(groups[0].name, "all");
        assert_eq!(groups[0].serials, vec!["B", "A"]);
        assert_eq!(groups[1].serials, vec!["A"]);
    }

    #[test]
    fn the_group_for_the_time_of_day_is_suggested() {
        let group = |id: &str, hours: &str| crate::config::HomeGroupConfig {
            id: id.into(),
            hours: hours.into(),
            ..Default::default()
        };
        let groups = vec![
            group("living", "06:00-18:00"),
            group("house", "18:00-21:30"),
            group("bedrooms", "21:30-06:00"),
            group("guests", ""),
        ];
        let at = |clock: &str| parse_clock(clock).unwrap();
        let heat = Some(HouseDirection::Heat);
        let suggest = |minute, average| suggest_group(&groups, minute, heat, average);
        assert_eq!(suggest(at("07:00"), Some(66.0)).as_deref(), Some("living"));
        assert_eq!(suggest(at("19:00"), Some(66.0)).as_deref(), Some("house"));
        assert_eq!(
            suggest(at("23:00"), Some(66.0)).as_deref(),
            Some("bedrooms")
        );
        assert_eq!(suggest(at("02:00"), None).as_deref(), Some("bedrooms"));
        // Warm already while the house heats: nothing needs to run.
        assert_eq!(suggest(at("23:00"), Some(77.0)).as_deref(), Some("off"));
        assert_eq!(
            suggest_group(&groups[3..], at("12:00"), heat, Some(66.0)),
            None
        );
        assert!(!in_hours("25:00-06:00", at("02:00")));
    }

    #[test]
    fn named_zones_come_first() {
        let mut a = zone("off");
        a.name = "Living room".into();
        let mut b = zone("off");
        b.name = "Guest room".into();
        let mut c = zone("off");
        c.name = "Study".into();
        let zones = vec![a, b, c];
        let ordered = order_zones(&zones, &["guest ROOM".to_string()]);
        let names: Vec<&str> = ordered.iter().map(|zone| zone.name.as_str()).collect();
        assert_eq!(names, ["Guest room", "Living room", "Study"]);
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
    #[test]
    fn a_sample_from_an_unset_clock_is_dated_by_its_arrival() {
        let now = 1_796_960_000.0;
        // Just after the epoch: the monitor's clock reset.
        assert_eq!(sample_time(Some(4_764), now), now);
        // A batch sample ten minutes old keeps its own time.
        assert_eq!(sample_time(Some(1_796_959_400), now), 1_796_959_400.0);
        // A clock ahead of ours is clamped; no timestamp means now.
        assert_eq!(sample_time(Some(1_796_960_600), now), now);
        assert_eq!(sample_time(None, now), now);
    }

    #[test]
    fn a_warm_up_holds_then_eases_down_to_the_set_temperature() {
        let settings = HomeZoneSettings {
            target_temp_f: 69,
            warm_up_started_at: Some(NOW),
            ..enabled_settings()
        };
        let at = |minutes: f64| {
            settings
                .clone()
                .in_effect(NOW + minutes * 60.0, HouseDirection::Heat)
                .target_temp_f
        };
        assert_eq!(at(0.0), 77);
        assert_eq!(at(30.0), 77);
        assert_eq!(at(60.0), 75);
        assert_eq!(at(90.0), 73);
        assert_eq!(at(120.0), 71);
        assert_eq!(at(150.0), 69);
        assert!(
            settings
                .warm_up(NOW + 150.0 * 60.0, HouseDirection::Heat)
                .is_none()
        );
        // Not while the house cools, nor in a room that is off.
        assert!(settings.warm_up(NOW, HouseDirection::Cool).is_none());
        let off = HomeZoneSettings {
            mode: ZoneMode::Off,
            ..settings.clone()
        };
        assert!(off.warm_up(NOW, HouseDirection::Heat).is_none());
        // Never into hot, and never below a set temperature already there.
        for (set_to, aims_at) in [(77, 82), (84, 84)] {
            let warm = HomeZoneSettings {
                target_temp_f: set_to,
                ..settings.clone()
            };
            let warm_up = warm.warm_up(NOW, HouseDirection::Heat).unwrap();
            assert_eq!(warm_up.target_temp_f, aims_at);
        }
    }

    #[test]
    fn a_warm_up_starts_once_and_ends_when_the_room_is_turned_off() {
        let mut den = zone("off");
        den.serial = "A".into();
        let (home, _dir) = test_home(vec![den], &[]);
        home.write().direction = Some(HouseDirection::Heat);
        let update = |mode: Option<&str>, warm_up: Option<bool>| {
            home.update_zone_settings(
                "A",
                HomeZoneSettingsUpdate {
                    sensor_mac: None,
                    mode: mode.map(str::to_string),
                    target_temp_f: None,
                    warm_up,
                },
            )
        };
        assert!(update(None, Some(true)).is_err(), "the room is off");
        let first = update(Some("auto"), Some(true)).unwrap().warm_up_started_at;
        assert!(first.is_some());
        let boosted = DEFAULT_TARGET_TEMP_F + WARM_UP_BOOST_F;
        let (_, settings, _, decision) = home.decide_zone_now("A", unix_now()).unwrap();
        assert_eq!(settings.target_temp_f, boosted);
        assert_eq!(commanded_mode(&decision), Some(HvacControlMode::Heat));
        let shown = home.snapshot().zones[0].clone();
        assert_eq!(shown.settings.target_temp_f, DEFAULT_TARGET_TEMP_F);
        assert_eq!(shown.warm_up.unwrap().target_temp_f, boosted);
        // Asked for again, e.g. by Goodnight after a routine, it carries on.
        assert_eq!(update(None, Some(true)).unwrap().warm_up_started_at, first);
        assert_eq!(update(Some("off"), None).unwrap().warm_up_started_at, None);
        assert_eq!(update(Some("auto"), None).unwrap().warm_up_started_at, None);
        home.write().direction = Some(HouseDirection::Cool);
        assert!(update(None, Some(true)).is_err(), "the house cools");
    }

    #[test]
    fn a_running_unit_follows_a_raised_set_temperature() {
        // Heating at 23.0 C for 70F when a warm-up asks for 77F.
        let mut running = zone("heat");
        running.heat_setpoint_c = Some(23.0);
        let decide = |target_temp_f: i64, zone: &HomeZone, runtime: &ZoneRuntime| {
            decide_zone(
                zone,
                &HomeZoneSettings {
                    target_temp_f,
                    ..enabled_settings()
                },
                Some(&reading_f(70.0)),
                runtime,
                &HomeConfig::default(),
                NOW,
                HouseDirection::Heat,
            )
        };
        let runtime = ZoneRuntime::default();
        let ZoneDecision::Command { command, .. } = decide(77, &running, &runtime) else {
            panic!("expected a command");
        };
        assert_eq!(command.mode, HvacControlMode::Heat);
        assert_eq!(command.setpoint_c, Some(27.0));
        // Once the unit has it, or when less is asked for, it is left alone.
        running.heat_setpoint_c = Some(27.0);
        assert!(commanded_mode(&decide(77, &running, &runtime)).is_none());
        assert!(commanded_mode(&decide(70, &running, &runtime)).is_none());
        // The next start does not keep the warm-up's higher setpoint.
        let mut resting = zone("off");
        resting.heat_setpoint_c = Some(27.0);
        let ZoneDecision::Command { command, .. } = decide(72, &resting, &runtime) else {
            panic!("expected a command");
        };
        assert_eq!(command.setpoint_c, Some(24.0));
    }

    fn lock_report(locked: Option<bool>, state_changed_at: i64) -> LockStatus {
        LockStatus {
            name: "Front door".into(),
            model: None,
            locked,
            open_status: None,
            state_changed_at: Some(state_changed_at),
            battery_percent: None,
            online: true,
            rssi_dbm: None,
            auto_lock: false,
            esn: "ESN".into(),
            gateway: false,
        }
    }

    #[test]
    fn the_door_shows_what_was_commanded_until_the_lock_reports() {
        let command = |locked: bool| {
            Some(LockCommand {
                locked,
                at: NOW,
                awaiting_report: true,
            })
        };
        let show = |report: Option<bool>, shown: Option<bool>, command, after: f64| {
            let shown = lock_report(shown, NOW as i64);
            let report = lock_report(report, NOW as i64 - 500);
            let (status, confirmed) =
                lock_state_to_show(report, Some(&shown), command, NOW + after);
            (status.locked, confirmed)
        };
        for locked in [true, false] {
            // The old state, or a code that says neither, is not news yet.
            for report in [Some(!locked), None] {
                assert_eq!(
                    show(report, Some(locked), command(locked), 15.0),
                    (Some(locked), false)
                );
            }
            assert_eq!(
                show(Some(locked), Some(locked), command(locked), 15.0),
                (Some(locked), true)
            );
            // A command that did not take is not shown as done for long.
            assert_eq!(
                show(Some(!locked), Some(locked), command(locked), 90.0),
                (Some(!locked), true)
            );
        }
        // Unclear for good: an unlocked door stays unlocked, so it can still
        // be locked and alerted on; "locked" needs the lock's word.
        assert_eq!(
            show(None, Some(false), command(false), 900.0),
            (Some(false), false)
        );
        assert_eq!(show(None, Some(true), command(true), 90.0), (None, false));
        // Once the lock confirmed a command, a change by hand shows at once.
        let confirmed = Some(LockCommand {
            locked: false,
            at: NOW,
            awaiting_report: false,
        });
        assert_eq!(
            show(Some(true), Some(false), confirmed, 20.0),
            (Some(true), true)
        );
    }
}
