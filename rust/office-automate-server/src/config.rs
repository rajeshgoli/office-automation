use std::{
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use chrono::DateTime;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub struct AppConfig {
    pub orchestrator: OrchestratorConfig,
    pub room_mode: RoomModeConfig,
    pub presence: PresenceConfig,
    pub qingping: QingpingConfig,
    pub home: HomeConfig,
    pub yolink: YoLinkConfig,
    pub artifacts: ArtifactConfig,
    pub cloudflare_access: CloudflareAccessConfig,
    pub erv: ErvConfig,
    pub blinds: BlindsConfig,
    pub smart_life: SmartLifeConfig,
    pub mitsubishi: MitsubishiConfig,
    pub thresholds: ThresholdsConfig,
    pub telemetry: TelemetryConfig,
    pub runtime: RuntimeConfig,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RoomModeConfig {
    pub renovation: bool,
    pub climate_automation_enabled: bool,
    pub contact_sensors_enabled: bool,
    pub air_quality_sensors_enabled: bool,
}

impl Default for RoomModeConfig {
    fn default() -> Self {
        Self {
            renovation: false,
            climate_automation_enabled: true,
            contact_sensors_enabled: true,
            air_quality_sensors_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PresenceConfig {
    pub enabled: bool,
    pub poll_interval_seconds: u64,
    pub command_timeout_seconds: u64,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            poll_interval_seconds: 5,
            command_timeout_seconds: 10,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct TelemetryConfig {
    pub repos: Vec<PathBuf>,
    pub tool_usage_db: Option<PathBuf>,
    pub session_tool_usage_db: Option<PathBuf>,
    pub codex_events_db: Option<PathBuf>,
    pub session_manager_sessions: Option<PathBuf>,
    pub telemetry_db: Option<PathBuf>,
    pub engram_db: Option<PathBuf>,
    pub engram_registry: Option<PathBuf>,
    pub days: u64,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct OrchestratorConfig {
    pub host: String,
    pub port: u16,
    pub admin_emails: Vec<String>,
    pub auth_username: Option<String>,
    pub auth_password: Option<String>,
    pub google_oauth: Option<GoogleOAuthConfig>,
    pub controller_ipc_token: Option<String>,
}

impl Default for OrchestratorConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8080,
            admin_emails: Vec::new(),
            auth_username: None,
            auth_password: None,
            google_oauth: None,
            controller_ipc_token: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GoogleOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    pub allowed_emails: Vec<String>,
    pub token_expiry_days: i64,
    pub device_flow_enabled: bool,
    pub jwt_secret: Option<String>,
    pub trusted_networks: Vec<String>,
}

impl Default for GoogleOAuthConfig {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            client_secret: String::new(),
            allowed_emails: Vec::new(),
            token_expiry_days: 7,
            device_flow_enabled: true,
            jwt_secret: None,
            trusted_networks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct QingpingConfig {
    pub mqtt_broker: String,
    pub mqtt_port: u16,
    pub mqtt_username: Option<String>,
    pub mqtt_password: Option<String>,
    pub device_mac: Option<String>,
    pub report_interval: u64,
}

impl Default for QingpingConfig {
    fn default() -> Self {
        Self {
            mqtt_broker: "127.0.0.1".to_string(),
            mqtt_port: 1883,
            mqtt_username: None,
            mqtt_password: None,
            device_mac: None,
            report_interval: 60,
        }
    }
}

/// The house: Qingping monitors on the shared MQTT broker and the zones of a
/// second Kumo site on the office account. Zone pairing, bands and the
/// per-zone automation switch live in the database (edited from the Home tab);
/// this only names the devices and the timing.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct HomeConfig {
    pub enabled: bool,
    /// Master switch for automated zone writes. A zone also has to be paired
    /// and switched on in the Home tab.
    pub active_control_enabled: bool,
    /// Kumo site that holds the house zones, matched case-insensitively.
    pub kumo_site_name: String,
    pub poll_interval_seconds: u64,
    /// A reading older than this does not drive a zone.
    pub sensor_stale_seconds: u64,
    /// Report interval pushed to the home monitors at startup.
    pub sensor_report_interval_seconds: i64,
    /// The Air Monitor Lite uploads one sample per 15 minutes whatever its
    /// report interval says. A realtime request (MQTT type 12) makes it send
    /// one every this many seconds instead. 0 turns it off.
    pub sensor_realtime_interval_seconds: u64,
    /// How often the realtime request is renewed. Each request asks for three
    /// times this, so one missed renewal does not stop the stream.
    pub sensor_realtime_renew_seconds: u64,
    /// Store at most one reading per monitor per this many seconds.
    pub sensor_store_interval_seconds: u64,
    /// How long automation leaves a zone alone after it is changed by hand,
    /// from the Home tab or from the Kumo app.
    pub manual_hold_minutes: u64,
    /// Minimum time between two automated writes to the same zone.
    pub min_action_interval_seconds: u64,
    /// Zone names, case-insensitive, listed first in the apps in this order.
    /// Zones not named follow in Kumo's order.
    pub zone_order: Vec<String>,
    pub sensors: Vec<HomeSensorConfig>,
    /// One-tap scenes in the apps, such as Goodnight.
    pub scenes: Vec<HomeSceneConfig>,
    /// Rooms the apps turn on or off together, such as Bedrooms.
    pub groups: Vec<HomeGroupConfig>,
    /// Rooms set at times of day, every day, the way a scene sets them.
    pub schedules: Vec<HomeScheduleConfig>,
    pub alerts: HomeAlertConfig,
    pub pollen: HomePollenConfig,
    /// Filled from the top-level `philips_home_access:` section.
    #[serde(skip)]
    pub lock: PhilipsHomeAccessConfig,
    /// Filled from the top-level `hubspace:` section.
    #[serde(skip)]
    pub hubspace: HubspaceConfig,
    pub garage: HomeGarageConfig,
}

/// The garage door, through a ratgdo board running ESPHome with MQTT to the
/// OA broker. Off until `topic_prefix` is set.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HomeGarageConfig {
    /// The board's ESPHome `mqtt.topic_prefix`, e.g. `ratgdo/garage`.
    pub topic_prefix: String,
    /// What the apps call it.
    pub name: String,
    /// When absent, keep using the existing sensor broker.
    pub mqtt_tls: Option<GarageMqttTls>,
}

/// A dedicated MQTT broker for the garage. Only paths, no secrets, appear
/// in the application config. Switching back to plaintext is never automatic.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GarageMqttTls {
    pub listen: std::net::SocketAddr,
    pub server_cert: PathBuf,
    pub server_key: PathBuf,
    pub password_file: PathBuf,
    /// Bring up the TLS listener without changing where the apps send
    /// commands. Once false, the garage uses only the TLS broker.
    #[serde(default)]
    pub stage_only: bool,
}

impl Default for HomeGarageConfig {
    fn default() -> Self {
        Self {
            topic_prefix: String::new(),
            name: "Garage".to_string(),
            mqtt_tls: None,
        }
    }
}

impl HomeGarageConfig {
    pub fn enabled(&self) -> bool {
        !self.topic_prefix.trim().is_empty()
    }
}

/// Rooms turned on or off together from one tile in the apps.
#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct HomeGroupConfig {
    /// URL-safe id, e.g. `bedrooms`.
    pub id: String,
    /// What the tile says.
    pub name: String,
    /// Kumo zone names, case-insensitive. Empty means every room.
    pub rooms: Vec<String>,
    /// Local times the apps suggest this group, e.g. `21:30-06:00`. Empty:
    /// never suggested.
    pub hours: String,
}

/// A one-tap scene: set some rooms and optionally lock the front door.
#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct HomeSceneConfig {
    /// URL-safe id, e.g. `goodnight`.
    pub id: String,
    /// What the button says.
    pub name: String,
    pub lock_door: bool,
    /// The phone running the scene also turns on its nightlight (a
    /// Bluetooth Hatch Rest the phone talks to directly).
    pub nightlight: bool,
    pub rooms: Vec<HomeSceneRoomConfig>,
}

/// At `at` (local `HH:MM`, every day) the rooms are set as listed. A room
/// changed in the Kumo app or on the remote is set too.
#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct HomeScheduleConfig {
    pub at: String,
    pub rooms: Vec<HomeSceneRoomConfig>,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct HomeSceneRoomConfig {
    /// Kumo zone name, case-insensitive.
    pub name: String,
    /// off, auto, heat or cool.
    pub mode: String,
    /// Leave out to keep the room's current set temperature.
    pub target_temp_f: Option<i64>,
    /// Run the room warmer first, then ease down to its set temperature.
    pub warm_up: bool,
}

/// When the house raises an alert for the phones to notify on.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HomeAlertConfig {
    /// Local hours; night runs from `night_start_hour` to `night_end_hour`.
    pub night_start_hour: u32,
    pub night_end_hour: u32,
    /// The front door has been unlocked this long at night.
    pub door_unlocked_minutes: u64,
    /// A room's CO2 at or above this is very stale; it clears below
    /// `very_stale_clear_ppm`.
    pub very_stale_ppm: i64,
    pub very_stale_clear_ppm: i64,
    /// A monitor's battery at or below this percent is low; it clears at
    /// `battery_clear_percent`.
    pub battery_low_percent: i64,
    pub battery_clear_percent: i64,
    /// A monitor silent this long is offline.
    pub monitor_offline_minutes: u64,
}

impl Default for HomeAlertConfig {
    fn default() -> Self {
        Self {
            night_start_hour: 22,
            night_end_hour: 6,
            door_unlocked_minutes: 10,
            very_stale_ppm: 2000,
            very_stale_clear_ppm: 1500,
            battery_low_percent: 15,
            battery_clear_percent: 25,
            monitor_offline_minutes: 30,
        }
    }
}

/// Outdoor pollen from the Google Pollen API. Off without an API key.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct HomePollenConfig {
    pub api_key: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub refresh_minutes: u64,
    /// A pollen type at or above this Universal Pollen Index (0-5; 4 is
    /// High) raises an alert once a day.
    pub alert_index: i64,
}

impl Default for HomePollenConfig {
    fn default() -> Self {
        Self {
            api_key: None,
            latitude: 0.0,
            longitude: 0.0,
            refresh_minutes: 180,
            alert_index: 4,
        }
    }
}

impl HomePollenConfig {
    pub fn enabled(&self) -> bool {
        self.api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
    }
}

impl Default for HomeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            active_control_enabled: false,
            kumo_site_name: "Home".to_string(),
            poll_interval_seconds: 60,
            sensor_stale_seconds: 10 * 60,
            sensor_report_interval_seconds: 60,
            sensor_realtime_interval_seconds: 60,
            sensor_realtime_renew_seconds: 5 * 60,
            sensor_store_interval_seconds: 60,
            manual_hold_minutes: 120,
            min_action_interval_seconds: 10 * 60,
            zone_order: Vec::new(),
            sensors: Vec::new(),
            scenes: Vec::new(),
            groups: Vec::new(),
            schedules: Vec::new(),
            alerts: HomeAlertConfig::default(),
            pollen: HomePollenConfig::default(),
            lock: PhilipsHomeAccessConfig::default(),
            hubspace: HubspaceConfig::default(),
            garage: HomeGarageConfig::default(),
        }
    }
}

/// Smart plugs on a HubSpace account, switched from the apps.
#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HubspaceConfig {
    pub email: String,
    pub password: String,
    pub poll_interval_seconds: u64,
    /// Plugs to show, in this order. Empty shows every plug on the account
    /// under its HubSpace name.
    pub plugs: Vec<HubspacePlugConfig>,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct HubspacePlugConfig {
    /// What the apps call it; empty keeps the HubSpace name.
    pub name: String,
    /// The plug's name in the HubSpace app, case-insensitive.
    pub device: String,
}

impl HubspaceConfig {
    pub fn is_configured(&self) -> bool {
        !self.email.trim().is_empty() && !self.password.is_empty()
    }
}

impl Default for HubspaceConfig {
    fn default() -> Self {
        Self {
            email: String::new(),
            password: String::new(),
            poll_interval_seconds: 60,
            plugs: Vec::new(),
        }
    }
}

impl std::fmt::Debug for HubspaceConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted = |value: &str| if value.is_empty() { "" } else { "<redacted>" };
        formatter
            .debug_struct("HubspaceConfig")
            .field("email", &redacted(&self.email))
            .field("password", &redacted(&self.password))
            .field("poll_interval_seconds", &self.poll_interval_seconds)
            .field("plugs", &self.plugs)
            .finish()
    }
}

/// The front door lock, through the Philips Home Access cloud. The account
/// should be one the lock is shared to, not the owner's: Philips keeps one
/// session per account, so this one signs out any phone using it.
///
/// `sign_key_pem`, `encrypt_key_hex` and `login_token` are constants of the
/// Philips Home Access app, the same for every user. They live in the
/// gitignored config, not in the repository.
#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PhilipsHomeAccessConfig {
    pub username: String,
    pub password: String,
    /// The region entry picked from the login response.
    pub region: String,
    /// Lock to show, matched case-insensitively on its nickname. Empty takes
    /// the first lock on the account.
    pub lock_name: String,
    pub poll_interval_seconds: u64,
    /// Allow unlocking from OA. Locking is always allowed.
    pub allow_unlock: bool,
    pub sign_key_pem: String,
    pub encrypt_key_hex: String,
    pub login_token: String,
}

impl PhilipsHomeAccessConfig {
    pub fn is_configured(&self) -> bool {
        [
            &self.username,
            &self.password,
            &self.sign_key_pem,
            &self.encrypt_key_hex,
            &self.login_token,
        ]
        .iter()
        .all(|value| !value.trim().is_empty())
    }
}

impl Default for PhilipsHomeAccessConfig {
    fn default() -> Self {
        Self {
            username: String::new(),
            password: String::new(),
            region: "PhilipsNorthAmerica".to_string(),
            lock_name: String::new(),
            poll_interval_seconds: 60,
            allow_unlock: true,
            sign_key_pem: String::new(),
            encrypt_key_hex: String::new(),
            login_token: String::new(),
        }
    }
}

impl std::fmt::Debug for PhilipsHomeAccessConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted = |value: &str| if value.is_empty() { "" } else { "<redacted>" };
        formatter
            .debug_struct("PhilipsHomeAccessConfig")
            .field("username", &redacted(&self.username))
            .field("password", &redacted(&self.password))
            .field("region", &self.region)
            .field("lock_name", &self.lock_name)
            .field("poll_interval_seconds", &self.poll_interval_seconds)
            .field("allow_unlock", &self.allow_unlock)
            .field("sign_key_pem", &redacted(&self.sign_key_pem))
            .field("encrypt_key_hex", &redacted(&self.encrypt_key_hex))
            .field("login_token", &redacted(&self.login_token))
            .finish()
    }
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct HomeSensorConfig {
    pub mac: String,
    /// Default label; the Home tab can rename it.
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ArtifactConfig {
    pub office_climate_signing_cert_sha256: Option<String>,
    pub apksigner_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CloudflareAccessConfig {
    pub account_id: Option<String>,
    pub app_id: Option<String>,
    pub jwt_audience: Option<String>,
    pub device_policy_id: Option<String>,
    pub api_token: Option<String>,
    pub api_base_url: String,
}

impl Default for CloudflareAccessConfig {
    fn default() -> Self {
        Self {
            account_id: None,
            app_id: None,
            jwt_audience: None,
            device_policy_id: None,
            api_token: None,
            api_base_url: "https://api.cloudflare.com/client/v4".to_string(),
        }
    }
}

impl CloudflareAccessConfig {
    pub fn device_policy_sync_configured(&self) -> bool {
        self.account_id
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
            && self
                .device_policy_id
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            && self
                .api_token
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
    }

    pub fn access_jwt_audience(&self) -> Option<&str> {
        self.jwt_audience
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct YoLinkMqttTls {
    #[serde(default)]
    pub auto_renew: bool,
    pub client_cert: PathBuf,
    pub client_key: PathBuf,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct YoLinkConfig {
    pub uaid: String,
    pub secret_key: String,
    pub http_url: String,
    pub mqtt_host: String,
    pub mqtt_port: u16,
    pub mqtt_tls: Option<YoLinkMqttTls>,
    pub reconnect_delay_seconds: u64,
}

impl YoLinkConfig {
    pub fn is_configured(&self) -> bool {
        !self.uaid.trim().is_empty() && !self.secret_key.trim().is_empty()
    }
}

impl Default for YoLinkConfig {
    fn default() -> Self {
        Self {
            uaid: String::new(),
            secret_key: String::new(),
            http_url: "https://api.yosmart.com".to_string(),
            mqtt_host: "api.yosmart.com".to_string(),
            mqtt_port: 8003,
            mqtt_tls: None,
            reconnect_delay_seconds: 5,
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MitsubishiConfig {
    #[serde(rename = "type")]
    pub device_type: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub device_serial: Option<String>,
    pub ip: Option<String>,
    pub active_control_enabled: bool,
    pub base_url: String,
    pub poll_interval_seconds: u64,
    pub status_timeout_seconds: u64,
}

impl MitsubishiConfig {
    pub fn is_configured(&self) -> bool {
        self.device_type == "kumo"
            && self
                .username
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            && self
                .password
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            && self
                .device_serial
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
    }
}

impl Default for MitsubishiConfig {
    fn default() -> Self {
        Self {
            device_type: "kumo".to_string(),
            username: None,
            password: None,
            device_serial: None,
            ip: None,
            active_control_enabled: false,
            base_url: "https://app-prod.kumocloud.com".to_string(),
            poll_interval_seconds: 600,
            status_timeout_seconds: 10,
        }
    }
}

/// Which transport issues ERV writes. Reads are always local — the cloud
/// cannot see the private speed data points at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ErvControlMode {
    /// Smart Life tap-to-run scenes. No local command is ever issued.
    #[default]
    Scene,
    /// Local Tuya commands, the pre-#154 behaviour.
    Local,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ErvConfig {
    #[serde(rename = "type")]
    pub device_type: String,
    pub ip: String,
    /// The ERV's MAC. When set and `ip` stops answering, the server finds the
    /// device's current DHCP lease by this MAC and uses it (#175).
    pub mac: Option<String>,
    pub device_id: String,
    pub local_key: String,
    pub active_control_enabled: bool,
    pub version: String,
    pub port: u16,
    pub status_timeout_seconds: u64,
    pub verify_delay_seconds: u64,
    pub smart_life_auth_file: Option<PathBuf>,
    pub smart_life_home_id: Option<String>,
    pub off_scene_id: Option<String>,
    pub quiet_scene_id: Option<String>,
    pub medium_scene_id: Option<String>,
    pub turbo_scene_id: Option<String>,
    pub quiet_negative_pressure_scene_id: Option<String>,
    pub medium_negative_pressure_scene_id: Option<String>,
    pub turbo_negative_pressure_scene_id: Option<String>,
    /// Which transport issues writes.
    pub control_mode: ErvControlMode,
    /// Local read-after-write, the only view of the true supply/exhaust speeds.
    pub local_readback_enabled: bool,
    /// Automatic local write when a scene trigger fails and local is healthy.
    pub local_write_fallback_enabled: bool,
}

impl ErvConfig {
    /// True when *some* transport can control the ERV. Mirrors `BlindsConfig`.
    pub fn is_configured(&self) -> bool {
        self.local_tuya_configured() || self.scene_configured()
    }

    /// True when local Tuya can be reached: credentials plus an address,
    /// either `ip` or a `mac` to find it by (#177).
    pub fn local_tuya_configured(&self) -> bool {
        self.device_type == "tuya"
            && (!self.ip.trim().is_empty()
                || self
                    .mac
                    .as_deref()
                    .is_some_and(|mac| !mac.trim().is_empty()))
            && !self.device_id.trim().is_empty()
            && !self.local_key.trim().is_empty()
    }

    /// True when the full normal-pressure scene set is present. The
    /// negative-pressure variants are resolved per write so a missing one fails
    /// loudly instead of silently substituting the normal-pressure scene.
    pub fn scene_configured(&self) -> bool {
        self.device_type == "tuya"
            && configured_value(self.smart_life_home_id.as_deref()).is_some()
            && configured_value(self.off_scene_id.as_deref()).is_some()
            && configured_value(self.quiet_scene_id.as_deref()).is_some()
            && configured_value(self.medium_scene_id.as_deref()).is_some()
            && configured_value(self.turbo_scene_id.as_deref()).is_some()
    }

    /// True when writes go over Smart Life scenes, so no local command is ever
    /// issued in normal operation.
    ///
    /// This asks only what transport is *selected*, deliberately: an incomplete
    /// scene matrix does not demote the deployment to local control, it fails
    /// the affected writes. Anything that reasons about which transport carries
    /// control must ask this, not whether the matrix happens to be complete.
    pub fn scene_control_selected(&self) -> bool {
        self.control_mode == ErvControlMode::Scene
    }

    /// True when *some* transport could carry a write.
    ///
    /// Deliberately weaker than [`Self::is_configured`]: scene control needs
    /// only a home id here, because which individual scene is missing is the
    /// writer's diagnostic to make. Gating writes on the complete matrix would
    /// reject a boot recovery that only needs the off scene, and would turn a
    /// precise missing-scene error into a vague "config incomplete".
    pub fn write_transport_configured(&self) -> bool {
        self.local_tuya_configured()
            || (self.device_type == "tuya" && self.smart_life_home_id().is_some())
    }

    /// True when local reads are both wanted and possible.
    pub fn local_readback_active(&self) -> bool {
        self.local_readback_enabled && self.local_tuya_configured()
    }

    pub fn smart_life_home_id(&self) -> Option<&str> {
        configured_value(self.smart_life_home_id.as_deref())
    }
}

fn configured_value(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

impl Default for ErvConfig {
    fn default() -> Self {
        Self {
            device_type: "tuya".to_string(),
            ip: String::new(),
            mac: None,
            device_id: String::new(),
            local_key: String::new(),
            active_control_enabled: false,
            version: "3.4".to_string(),
            port: 6668,
            status_timeout_seconds: 5,
            verify_delay_seconds: 1,
            smart_life_auth_file: None,
            smart_life_home_id: None,
            off_scene_id: None,
            quiet_scene_id: None,
            medium_scene_id: None,
            turbo_scene_id: None,
            quiet_negative_pressure_scene_id: None,
            medium_negative_pressure_scene_id: None,
            turbo_negative_pressure_scene_id: None,
            control_mode: ErvControlMode::Scene,
            local_readback_enabled: true,
            local_write_fallback_enabled: true,
        }
    }
}

/// Credentials shared by every Smart Life device (blinds, ERV scenes).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SmartLifeConfig {
    /// Shared Home Assistant Tuya integration identifier. Not a secret, but it
    /// has changed before and should not need a rebuild to track.
    pub client_id: String,
    /// Tuya switches, such as a wall light, the apps show with the smart
    /// plugs, in this order.
    pub switches: Vec<SmartLifeSwitchConfig>,
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SmartLifeSwitchConfig {
    /// What the apps call it; empty keeps the Smart Life name.
    pub name: String,
    /// The device id, as `smoke smart-life` lists it.
    pub device_id: String,
}

impl Default for SmartLifeConfig {
    fn default() -> Self {
        Self {
            client_id: crate::smart_life::DEFAULT_CLIENT_ID.to_string(),
            switches: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BlindsConfig {
    #[serde(rename = "type")]
    pub device_type: String,
    pub ip: String,
    pub device_id: String,
    pub local_key: String,
    pub active_control_enabled: bool,
    pub version: String,
    pub port: u16,
    pub status_timeout_seconds: u64,
    pub control_dp: String,
    pub open_value: String,
    pub close_value: String,
    pub smart_life_auth_file: Option<PathBuf>,
    pub smart_life_home_id: Option<String>,
    pub open_scene_id: Option<String>,
    pub close_scene_id: Option<String>,
}

impl BlindsConfig {
    pub fn is_configured(&self) -> bool {
        self.local_tuya_configured() || self.smart_life_scene_configured()
    }

    pub fn local_tuya_configured(&self) -> bool {
        self.device_type == "tuya"
            && !self.ip.trim().is_empty()
            && !self.device_id.trim().is_empty()
            && !self.local_key.trim().is_empty()
            && !self.control_dp.trim().is_empty()
    }

    pub fn smart_life_scene_configured(&self) -> bool {
        self.device_type == "tuya"
            && self
                .smart_life_home_id
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            && self
                .open_scene_id
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            && self
                .close_scene_id
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
    }
}

impl Default for BlindsConfig {
    fn default() -> Self {
        Self {
            device_type: "tuya".to_string(),
            ip: String::new(),
            device_id: String::new(),
            local_key: String::new(),
            active_control_enabled: false,
            version: "3.4".to_string(),
            port: 6668,
            status_timeout_seconds: 5,
            control_dp: "1".to_string(),
            open_value: "open".to_string(),
            close_value: "close".to_string(),
            smart_life_auth_file: None,
            smart_life_home_id: None,
            open_scene_id: None,
            close_scene_id: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct ThresholdsConfig {
    pub motion_timeout_seconds: u64,
    pub departure_verification_seconds: u64,
    pub door_open_threshold_minutes: u64,
    pub door_open_away_timeout_minutes: u64,
    pub co2_critical_ppm: i64,
    pub co2_critical_hysteresis_ppm: i64,
    pub co2_refresh_target_ppm: i64,
    pub co2_plateau_enabled: bool,
    pub co2_plateau_rate_threshold: f64,
    pub co2_plateau_window_minutes: u64,
    pub co2_plateau_min_co2: i64,
    pub co2_plateau_release_delta_ppm: i64,
    pub co2_history_size: usize,
    pub co2_adaptive_speed_enabled: bool,
    pub co2_rate_turbo_threshold: f64,
    pub co2_rate_medium_threshold: f64,
    pub co2_rate_quiet_threshold: f64,
    pub co2_turbo_duration_minutes: u64,
    pub min_away_seconds_before_erv: u64,
    pub erv_min_dwell_seconds: u64,
    pub erv_door_open_grace_seconds: u64,
    pub erv_door_close_grace_seconds: u64,
    pub tvoc_away_enabled: bool,
    pub tvoc_away_threshold: i64,
    pub tvoc_away_target: i64,
    pub tvoc_away_history_size: usize,
    pub tvoc_plateau_rate_threshold: f64,
    pub tvoc_rate_turbo_threshold: f64,
    pub tvoc_rate_medium_threshold: f64,
    pub tvoc_rate_quiet_threshold: f64,
    pub hvac_min_temp_f: i64,
    pub hvac_critical_temp_f: i64,
    pub hvac_heat_on_temp_f: i64,
    pub hvac_heat_off_temp_f: i64,
    pub hvac_away_heat_on_temp_f: i64,
    pub hvac_away_heat_off_temp_f: i64,
    pub sensor_stale_hours: u64,
    pub mac_arrival_window_seconds: u64,
    pub hvac_cool_setpoint_f: i64,
    pub hvac_cool_off_temp_f: i64,
    pub hvac_cool_on_temp_f: i64,
    pub hvac_door_open_grace_seconds: u64,
    pub expected_occupancy_start: String,
    pub expected_occupancy_end: String,
    pub away_stale_flush_enabled: bool,
    pub away_stale_flush_interval_hours: u64,
    pub away_stale_flush_duration_minutes: u64,
    pub away_stale_flush_speed: String,
    pub post_renovation_enabled: bool,
    pub post_renovation_expires_at: Option<String>,
    pub post_renovation_tvoc_threshold: i64,
    pub post_renovation_present_tvoc_target: i64,
    pub post_renovation_away_tvoc_target: i64,
    pub post_renovation_min_speed: String,
    pub post_renovation_negative_pressure: bool,
    pub post_renovation_departure_verification_seconds: u64,
}

impl Default for ThresholdsConfig {
    fn default() -> Self {
        Self {
            motion_timeout_seconds: 60,
            departure_verification_seconds: 120,
            door_open_threshold_minutes: 5,
            door_open_away_timeout_minutes: 5,
            co2_critical_ppm: 2000,
            co2_critical_hysteresis_ppm: 200,
            co2_refresh_target_ppm: 500,
            co2_plateau_enabled: true,
            co2_plateau_rate_threshold: 0.5,
            co2_plateau_window_minutes: 10,
            co2_plateau_min_co2: 600,
            co2_plateau_release_delta_ppm: 100,
            co2_history_size: 40,
            co2_adaptive_speed_enabled: true,
            co2_rate_turbo_threshold: 8.0,
            co2_rate_medium_threshold: 2.0,
            co2_rate_quiet_threshold: 0.5,
            co2_turbo_duration_minutes: 30,
            min_away_seconds_before_erv: 60,
            erv_min_dwell_seconds: 180,
            erv_door_open_grace_seconds: 180,
            erv_door_close_grace_seconds: 180,
            tvoc_away_enabled: true,
            tvoc_away_threshold: 200,
            tvoc_away_target: 40,
            tvoc_away_history_size: 40,
            tvoc_plateau_rate_threshold: 0.3,
            tvoc_rate_turbo_threshold: 5.0,
            tvoc_rate_medium_threshold: 1.5,
            tvoc_rate_quiet_threshold: 0.3,
            hvac_min_temp_f: 68,
            hvac_critical_temp_f: 55,
            hvac_heat_on_temp_f: 71,
            hvac_heat_off_temp_f: 75,
            hvac_away_heat_on_temp_f: crate::status::DEFAULT_AWAY_HEAT_ON_TEMP_F,
            hvac_away_heat_off_temp_f: crate::status::DEFAULT_AWAY_HEAT_OFF_TEMP_F,
            sensor_stale_hours: 10,
            mac_arrival_window_seconds: 600,
            hvac_cool_setpoint_f: 78,
            hvac_cool_off_temp_f: 78,
            hvac_cool_on_temp_f: 81,
            hvac_door_open_grace_seconds: 180,
            expected_occupancy_start: "07:00".to_string(),
            expected_occupancy_end: "22:00".to_string(),
            away_stale_flush_enabled: true,
            away_stale_flush_interval_hours: 8,
            away_stale_flush_duration_minutes: 30,
            away_stale_flush_speed: "medium".to_string(),
            post_renovation_enabled: false,
            post_renovation_expires_at: None,
            post_renovation_tvoc_threshold: 150,
            post_renovation_present_tvoc_target: 120,
            post_renovation_away_tvoc_target: 40,
            post_renovation_min_speed: "quiet".to_string(),
            post_renovation_negative_pressure: false,
            post_renovation_departure_verification_seconds: 30,
        }
    }
}

impl ThresholdsConfig {
    pub fn post_renovation_active_at(&self, now: f64) -> bool {
        if !self.post_renovation_enabled {
            return false;
        }

        let Some(expires_at) = self.post_renovation_expires_at.as_deref() else {
            return true;
        };

        let Ok(expires_at) = DateTime::parse_from_rfc3339(expires_at) else {
            return false;
        };
        now < expires_at.timestamp_millis() as f64 / 1_000.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    pub root: PathBuf,
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub database_path: PathBuf,
    pub frontend_dist: PathBuf,
    pub artifacts_dir: PathBuf,
    pub legacy_apk_path: PathBuf,
    pub base_url: Option<String>,
    pub public_url: Option<String>,
    pub mqtt_host: String,
    pub mqtt_port: u16,
    pub telemetry_db_path: PathBuf,
    pub session_tool_usage_db_path: PathBuf,
    pub tool_usage_db_path: PathBuf,
    pub engram_db_path: PathBuf,
    pub engram_registry_path: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct FileConfig {
    orchestrator: OrchestratorConfig,
    room_mode: RoomModeConfig,
    presence: PresenceConfig,
    qingping: QingpingConfig,
    home: HomeConfig,
    philips_home_access: PhilipsHomeAccessConfig,
    hubspace: HubspaceConfig,
    yolink: YoLinkConfig,
    artifacts: ArtifactConfig,
    cloudflare_access: CloudflareAccessConfig,
    erv: ErvConfig,
    blinds: BlindsConfig,
    smart_life: SmartLifeConfig,
    mitsubishi: MitsubishiConfig,
    thresholds: ThresholdsConfig,
    telemetry: TelemetryConfig,
    pollen_airquality_weather: Option<GoogleMapsConfig>,
}

/// One Google Maps Platform key, and the house's location, shared by the
/// Pollen, Air Quality and Weather APIs.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct GoogleMapsConfig {
    api_key: Option<String>,
    /// `"latitude, longitude"`, as Google Maps copies it.
    lat_long: Option<String>,
}

impl GoogleMapsConfig {
    /// Fills in pollen settings that `home.pollen` leaves unset.
    fn fill_pollen(self, pollen: &mut HomePollenConfig) -> Result<()> {
        if !pollen.enabled() {
            pollen.api_key = self.api_key;
        }
        if pollen.latitude == 0.0
            && pollen.longitude == 0.0
            && let Some(lat_long) = self.lat_long.as_deref()
        {
            (pollen.latitude, pollen.longitude) = parse_lat_long(lat_long)?;
        }
        Ok(())
    }
}

fn parse_lat_long(value: &str) -> Result<(f64, f64)> {
    let invalid = || {
        anyhow::anyhow!(
            "pollen_airquality_weather.lat_long {value:?} is not \"latitude, longitude\""
        )
    };
    let (latitude, longitude) = value.split_once(',').ok_or_else(invalid)?;
    let latitude: f64 = latitude.trim().parse().map_err(|_| invalid())?;
    let longitude: f64 = longitude.trim().parse().map_err(|_| invalid())?;
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return Err(invalid());
    }
    Ok((latitude, longitude))
}

impl AppConfig {
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        Self::load_with_env(path, |key| env::var(key).ok())
    }

    pub fn load_with_env(
        path: impl AsRef<Path>,
        env_lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Self> {
        let config_path = path.as_ref();
        let contents = fs::read_to_string(config_path)
            .with_context(|| format!("failed to read config {}", config_path.display()))?;
        let file_config: FileConfig = serde_yaml::from_str(&contents)
            .with_context(|| format!("failed to parse config {}", config_path.display()))?;

        Self::from_file_config(config_path, file_config, env_lookup)
    }

    fn from_file_config(
        config_path: &Path,
        mut file_config: FileConfig,
        env_lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Self> {
        if let Some(google) = file_config.pollen_airquality_weather.take() {
            google.fill_pollen(&mut file_config.home.pollen)?;
        }

        let root = env_lookup("OFFICE_AUTOMATE_ROOT")
            .map(PathBuf::from)
            .unwrap_or(env::current_dir().context("failed to determine current directory")?);

        let data_dir = env_lookup("OFFICE_AUTOMATE_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("data"));
        let home_dir = env_lookup("HOME").map(PathBuf::from);

        if let Some(host) = env_lookup("OFFICE_AUTOMATE_MQTT_HOST") {
            file_config.qingping.mqtt_broker = host;
        }

        if let Some(port) = env_lookup("OFFICE_AUTOMATE_MQTT_PORT") {
            file_config.qingping.mqtt_port = port
                .parse()
                .with_context(|| format!("invalid OFFICE_AUTOMATE_MQTT_PORT value {port:?}"))?;
        }

        if let Some(username) = env_lookup("OFFICE_AUTOMATE_QINGPING_MQTT_USERNAME") {
            file_config.qingping.mqtt_username = Some(username);
        }

        if let Some(password) = env_lookup("OFFICE_AUTOMATE_QINGPING_MQTT_PASSWORD") {
            file_config.qingping.mqtt_password = Some(password);
        }

        if let Some(uaid) = env_lookup("OFFICE_AUTOMATE_YOLINK_UAID") {
            file_config.yolink.uaid = uaid;
        }

        if let Some(secret_key) = env_lookup("OFFICE_AUTOMATE_YOLINK_SECRET_KEY") {
            file_config.yolink.secret_key = secret_key;
        }

        if let Some(username) = env_lookup("OFFICE_AUTOMATE_KUMO_USERNAME") {
            file_config.mitsubishi.username = Some(username);
        }

        if let Some(password) = env_lookup("OFFICE_AUTOMATE_KUMO_PASSWORD") {
            file_config.mitsubishi.password = Some(password);
        }

        if let Some(serial) = env_lookup("OFFICE_AUTOMATE_KUMO_DEVICE_SERIAL") {
            file_config.mitsubishi.device_serial = Some(serial);
        }

        if let Some(base_url) = env_lookup("OFFICE_AUTOMATE_KUMO_BASE_URL") {
            file_config.mitsubishi.base_url = base_url;
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_KUMO_ACTIVE_CONTROL_ENABLED") {
            file_config.mitsubishi.active_control_enabled =
                parse_bool_env("OFFICE_AUTOMATE_KUMO_ACTIVE_CONTROL_ENABLED", &enabled)?;
        }

        if let Some(ip) = env_lookup("OFFICE_AUTOMATE_ERV_IP") {
            file_config.erv.ip = ip;
        }

        if let Some(mac) = env_lookup("OFFICE_AUTOMATE_ERV_MAC") {
            file_config.erv.mac = Some(mac);
        }

        if let Some(device_id) = env_lookup("OFFICE_AUTOMATE_ERV_DEVICE_ID") {
            file_config.erv.device_id = device_id;
        }

        if let Some(local_key) = env_lookup("OFFICE_AUTOMATE_ERV_LOCAL_KEY") {
            file_config.erv.local_key = local_key;
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_ERV_ACTIVE_CONTROL_ENABLED") {
            file_config.erv.active_control_enabled =
                parse_bool_env("OFFICE_AUTOMATE_ERV_ACTIVE_CONTROL_ENABLED", &enabled)?;
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_ERV_SMART_LIFE_AUTH_FILE") {
            file_config.erv.smart_life_auth_file = Some(PathBuf::from(path));
        }

        if let Some(home_id) = env_lookup("OFFICE_AUTOMATE_ERV_SMART_LIFE_HOME_ID") {
            file_config.erv.smart_life_home_id = Some(home_id);
        }

        // The whole matrix, not just the home id: a partial set would look like
        // env configuration works while every write failed on a missing scene.
        for (variable, target) in [
            (
                "OFFICE_AUTOMATE_ERV_OFF_SCENE_ID",
                &mut file_config.erv.off_scene_id,
            ),
            (
                "OFFICE_AUTOMATE_ERV_QUIET_SCENE_ID",
                &mut file_config.erv.quiet_scene_id,
            ),
            (
                "OFFICE_AUTOMATE_ERV_MEDIUM_SCENE_ID",
                &mut file_config.erv.medium_scene_id,
            ),
            (
                "OFFICE_AUTOMATE_ERV_TURBO_SCENE_ID",
                &mut file_config.erv.turbo_scene_id,
            ),
            (
                "OFFICE_AUTOMATE_ERV_QUIET_NEGATIVE_PRESSURE_SCENE_ID",
                &mut file_config.erv.quiet_negative_pressure_scene_id,
            ),
            (
                "OFFICE_AUTOMATE_ERV_MEDIUM_NEGATIVE_PRESSURE_SCENE_ID",
                &mut file_config.erv.medium_negative_pressure_scene_id,
            ),
            (
                "OFFICE_AUTOMATE_ERV_TURBO_NEGATIVE_PRESSURE_SCENE_ID",
                &mut file_config.erv.turbo_negative_pressure_scene_id,
            ),
        ] {
            if let Some(scene_id) = env_lookup(variable) {
                *target = Some(scene_id);
            }
        }

        if let Some(mode) = env_lookup("OFFICE_AUTOMATE_ERV_CONTROL_MODE") {
            file_config.erv.control_mode = parse_erv_control_mode(&mode)?;
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_ERV_LOCAL_READBACK_ENABLED") {
            file_config.erv.local_readback_enabled =
                parse_bool_env("OFFICE_AUTOMATE_ERV_LOCAL_READBACK_ENABLED", &enabled)?;
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_ERV_LOCAL_WRITE_FALLBACK_ENABLED") {
            file_config.erv.local_write_fallback_enabled =
                parse_bool_env("OFFICE_AUTOMATE_ERV_LOCAL_WRITE_FALLBACK_ENABLED", &enabled)?;
        }

        // Trim and ignore blanks, matching scripts/refresh-erv-key.py exactly.
        // Secret and env injection routinely produce padded or empty values,
        // and disagreeing about them here would have the script authorize with
        // one app key while the server signed requests with another.
        if let Some(client_id) = env_lookup("OFFICE_AUTOMATE_SMART_LIFE_CLIENT_ID")
            && !client_id.trim().is_empty()
        {
            file_config.smart_life.client_id = client_id.trim().to_string();
        }

        if let Some(ip) = env_lookup("OFFICE_AUTOMATE_BLINDS_IP") {
            file_config.blinds.ip = ip;
        }

        if let Some(device_id) = env_lookup("OFFICE_AUTOMATE_BLINDS_DEVICE_ID") {
            file_config.blinds.device_id = device_id;
        }

        if let Some(local_key) = env_lookup("OFFICE_AUTOMATE_BLINDS_LOCAL_KEY") {
            file_config.blinds.local_key = local_key;
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_BLINDS_ACTIVE_CONTROL_ENABLED") {
            file_config.blinds.active_control_enabled =
                parse_bool_env("OFFICE_AUTOMATE_BLINDS_ACTIVE_CONTROL_ENABLED", &enabled)?;
        }

        if let Some(control_dp) = env_lookup("OFFICE_AUTOMATE_BLINDS_CONTROL_DP") {
            file_config.blinds.control_dp = control_dp;
        }

        if let Some(open_value) = env_lookup("OFFICE_AUTOMATE_BLINDS_OPEN_VALUE") {
            file_config.blinds.open_value = open_value;
        }

        if let Some(close_value) = env_lookup("OFFICE_AUTOMATE_BLINDS_CLOSE_VALUE") {
            file_config.blinds.close_value = close_value;
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_BLINDS_SMART_LIFE_AUTH_FILE") {
            file_config.blinds.smart_life_auth_file = Some(PathBuf::from(path));
        }

        if let Some(home_id) = env_lookup("OFFICE_AUTOMATE_BLINDS_SMART_LIFE_HOME_ID") {
            file_config.blinds.smart_life_home_id = Some(home_id);
        }

        if let Some(scene_id) = env_lookup("OFFICE_AUTOMATE_BLINDS_OPEN_SCENE_ID") {
            file_config.blinds.open_scene_id = Some(scene_id);
        }

        if let Some(scene_id) = env_lookup("OFFICE_AUTOMATE_BLINDS_CLOSE_SCENE_ID") {
            file_config.blinds.close_scene_id = Some(scene_id);
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_PRESENCE_ENABLED") {
            file_config.presence.enabled =
                parse_bool_env("OFFICE_AUTOMATE_PRESENCE_ENABLED", &enabled)?;
        }

        if let Some(seconds) = env_lookup("OFFICE_AUTOMATE_PRESENCE_POLL_INTERVAL_SECONDS") {
            file_config.presence.poll_interval_seconds = seconds.parse().with_context(|| {
                format!("invalid OFFICE_AUTOMATE_PRESENCE_POLL_INTERVAL_SECONDS value {seconds:?}")
            })?;
        }

        if let Some(seconds) = env_lookup("OFFICE_AUTOMATE_PRESENCE_COMMAND_TIMEOUT_SECONDS") {
            file_config.presence.command_timeout_seconds = seconds.parse().with_context(|| {
                format!(
                    "invalid OFFICE_AUTOMATE_PRESENCE_COMMAND_TIMEOUT_SECONDS value {seconds:?}"
                )
            })?;
        }

        if let Some(token) = env_lookup("OFFICE_AUTOMATE_CONTROLLER_IPC_TOKEN") {
            file_config.orchestrator.controller_ipc_token = Some(token);
        }

        if let Some(cert_sha256) = env_lookup("OFFICE_AUTOMATE_ANDROID_SIGNING_CERT_SHA256") {
            file_config.artifacts.office_climate_signing_cert_sha256 = Some(cert_sha256);
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_APKSIGNER") {
            file_config.artifacts.apksigner_path = Some(PathBuf::from(path));
        }

        if let Some(account_id) = env_lookup("OFFICE_AUTOMATE_CLOUDFLARE_ACCOUNT_ID") {
            file_config.cloudflare_access.account_id = Some(account_id);
        }

        if let Some(app_id) = env_lookup("OFFICE_AUTOMATE_CLOUDFLARE_ACCESS_APP_ID") {
            file_config.cloudflare_access.app_id = Some(app_id);
        }

        if let Some(audience) = env_lookup("OFFICE_AUTOMATE_CLOUDFLARE_ACCESS_JWT_AUDIENCE") {
            file_config.cloudflare_access.jwt_audience = Some(audience);
        }

        if let Some(policy_id) = env_lookup("OFFICE_AUTOMATE_CLOUDFLARE_DEVICE_POLICY_ID") {
            file_config.cloudflare_access.device_policy_id = Some(policy_id);
        }

        if let Some(api_token) = env_lookup("OFFICE_AUTOMATE_CLOUDFLARE_API_TOKEN") {
            file_config.cloudflare_access.api_token = Some(api_token);
        }

        if let Some(api_base_url) = env_lookup("OFFICE_AUTOMATE_CLOUDFLARE_API_BASE_URL") {
            file_config.cloudflare_access.api_base_url = api_base_url;
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_RENOVATION_MODE") {
            file_config.room_mode.renovation =
                parse_bool_env("OFFICE_AUTOMATE_RENOVATION_MODE", &enabled)?;
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_CLIMATE_AUTOMATION_ENABLED") {
            file_config.room_mode.climate_automation_enabled =
                parse_bool_env("OFFICE_AUTOMATE_CLIMATE_AUTOMATION_ENABLED", &enabled)?;
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_CONTACT_SENSORS_ENABLED") {
            file_config.room_mode.contact_sensors_enabled =
                parse_bool_env("OFFICE_AUTOMATE_CONTACT_SENSORS_ENABLED", &enabled)?;
        }

        if let Some(enabled) = env_lookup("OFFICE_AUTOMATE_AIR_QUALITY_SENSORS_ENABLED") {
            file_config.room_mode.air_quality_sensors_enabled =
                parse_bool_env("OFFICE_AUTOMATE_AIR_QUALITY_SENSORS_ENABLED", &enabled)?;
        }

        if let Some(admin_emails) = env_lookup("OFFICE_AUTOMATE_ADMIN_EMAILS") {
            file_config.orchestrator.admin_emails = admin_emails
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
                .collect();
        }

        if let Some(repos) = env_lookup("OFFICE_AUTOMATE_TELEMETRY_REPOS") {
            file_config.telemetry.repos = repos
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .collect();
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_TOOL_USAGE_DB") {
            file_config.telemetry.tool_usage_db = Some(PathBuf::from(path));
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_SESSION_TOOL_USAGE_DB") {
            file_config.telemetry.session_tool_usage_db = Some(PathBuf::from(path));
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_CODEX_EVENTS_DB") {
            file_config.telemetry.codex_events_db = Some(PathBuf::from(path));
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_SESSION_MANAGER_SESSIONS") {
            file_config.telemetry.session_manager_sessions = Some(PathBuf::from(path));
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_TELEMETRY_DB") {
            file_config.telemetry.telemetry_db = Some(PathBuf::from(path));
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_ENGRAM_DB") {
            file_config.telemetry.engram_db = Some(PathBuf::from(path));
        }

        if let Some(path) = env_lookup("OFFICE_AUTOMATE_ENGRAM_REGISTRY") {
            file_config.telemetry.engram_registry = Some(PathBuf::from(path));
        }

        if let Some(days) = env_lookup("OFFICE_AUTOMATE_TELEMETRY_DAYS") {
            file_config.telemetry.days = days.parse().with_context(|| {
                format!("invalid OFFICE_AUTOMATE_TELEMETRY_DAYS value {days:?}")
            })?;
        }
        file_config.telemetry.repos = file_config
            .telemetry
            .repos
            .into_iter()
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()))
            .collect();
        file_config.telemetry.codex_events_db = file_config
            .telemetry
            .codex_events_db
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()));
        file_config.telemetry.session_manager_sessions = file_config
            .telemetry
            .session_manager_sessions
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()));

        let telemetry_db_path = file_config
            .telemetry
            .telemetry_db
            .clone()
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()))
            .unwrap_or_else(|| data_dir.join("telemetry.db"));
        let default_session_tool_usage_db_path = home_dir
            .as_deref()
            .map(|home| {
                home.join(".local")
                    .join("share")
                    .join("claude-sessions")
                    .join("tool_usage.db")
            })
            .unwrap_or_else(|| data_dir.join("tool_usage.db"));
        let session_tool_usage_db_path = file_config
            .telemetry
            .session_tool_usage_db
            .clone()
            .or_else(|| file_config.telemetry.tool_usage_db.clone())
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()))
            .unwrap_or(default_session_tool_usage_db_path);
        let tool_usage_db_path = file_config
            .telemetry
            .tool_usage_db
            .clone()
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()))
            .unwrap_or_else(|| data_dir.join("tool_usage.db"));
        let engram_db_path = file_config
            .telemetry
            .engram_db
            .clone()
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()))
            .unwrap_or_else(|| data_dir.join("engram_state.db"));
        let engram_registry_path = file_config
            .telemetry
            .engram_registry
            .clone()
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()))
            .unwrap_or_else(|| data_dir.join("engram_concept_registry.md"));
        file_config.blinds.smart_life_auth_file = file_config
            .blinds
            .smart_life_auth_file
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()));
        file_config.erv.smart_life_auth_file = file_config
            .erv
            .smart_life_auth_file
            .map(|path| expand_home_relative_path(path, home_dir.as_deref()));

        let runtime = RuntimeConfig {
            frontend_dist: root.join("frontend").join("dist"),
            root,
            config_path: config_path.to_path_buf(),
            database_path: data_dir.join("office_climate.db"),
            artifacts_dir: data_dir.join("apps"),
            legacy_apk_path: data_dir.join("app-debug.apk"),
            data_dir,
            base_url: env_lookup("OFFICE_AUTOMATE_BASE_URL"),
            public_url: env_lookup("OFFICE_AUTOMATE_PUBLIC_URL"),
            mqtt_host: file_config.qingping.mqtt_broker.clone(),
            mqtt_port: file_config.qingping.mqtt_port,
            telemetry_db_path,
            session_tool_usage_db_path,
            tool_usage_db_path,
            engram_db_path,
            engram_registry_path,
        };

        Ok(Self {
            orchestrator: file_config.orchestrator,
            room_mode: file_config.room_mode,
            presence: file_config.presence,
            qingping: file_config.qingping,
            home: HomeConfig {
                lock: file_config.philips_home_access,
                hubspace: file_config.hubspace,
                ..file_config.home
            },
            yolink: file_config.yolink,
            artifacts: file_config.artifacts,
            cloudflare_access: file_config.cloudflare_access,
            erv: file_config.erv,
            blinds: file_config.blinds,
            smart_life: file_config.smart_life,
            mitsubishi: file_config.mitsubishi,
            thresholds: file_config.thresholds,
            telemetry: file_config.telemetry,
            runtime,
        })
    }
}

fn parse_erv_control_mode(value: &str) -> Result<ErvControlMode> {
    match value.trim().to_ascii_lowercase().as_str() {
        "scene" => Ok(ErvControlMode::Scene),
        "local" => Ok(ErvControlMode::Local),
        _ => anyhow::bail!(
            "invalid OFFICE_AUTOMATE_ERV_CONTROL_MODE value {value:?}; expected scene/local"
        ),
    }
}

fn parse_bool_env(name: &str, value: &str) -> Result<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => anyhow::bail!("invalid {name} value {value:?}; expected true/false"),
    }
}

fn expand_home_relative_path(path: PathBuf, home_dir: Option<&Path>) -> PathBuf {
    let Some(home_dir) = home_dir else {
        return path;
    };
    let Some(raw_path) = path.to_str() else {
        return path;
    };
    if raw_path == "~" {
        return home_dir.to_path_buf();
    }
    raw_path
        .strip_prefix("~/")
        .map(|suffix| home_dir.join(suffix))
        .unwrap_or(path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn shared_google_block_fills_in_pollen() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let config_path = temp_dir.path().join("config.yaml");
        fs::write(
            &config_path,
            "pollen_airquality_weather:\n  api_key: \"shared-key\"\n  lat_long: '51.5, -0.1'\n",
        )
        .expect("write config");
        let config = AppConfig::load_with_env(&config_path, |key| match key {
            "OFFICE_AUTOMATE_ROOT" => Some(temp_dir.path().display().to_string()),
            _ => None,
        })
        .expect("config");
        assert!(config.home.pollen.enabled());
        assert_eq!(config.home.pollen.api_key.as_deref(), Some("shared-key"));
        assert_eq!(config.home.pollen.latitude, 51.5);
        assert_eq!(config.home.pollen.longitude, -0.1);
    }

    #[test]
    fn home_pollen_wins_over_the_shared_google_block() {
        let mut pollen = HomePollenConfig {
            api_key: Some("own-key".to_string()),
            latitude: 1.0,
            longitude: 2.0,
            ..HomePollenConfig::default()
        };
        GoogleMapsConfig {
            api_key: Some("shared-key".to_string()),
            lat_long: Some("51.5, -0.1".to_string()),
        }
        .fill_pollen(&mut pollen)
        .expect("fill");
        assert_eq!(pollen.api_key.as_deref(), Some("own-key"));
        assert_eq!((pollen.latitude, pollen.longitude), (1.0, 2.0));
    }

    #[test]
    fn rejects_a_malformed_lat_long() {
        for value in ["51.5", "north, west", "151.5, -0.1", "51.5, -200.1"] {
            assert!(parse_lat_long(value).is_err(), "{value}");
        }
        assert_eq!(parse_lat_long(" 51.5 ,-0.1 ").expect("parse"), (51.5, -0.1));
    }

    use super::*;

    #[test]
    fn orchestrator_default_binds_http_to_loopback() {
        let config = OrchestratorConfig::default();

        assert_eq!(config.host, "127.0.0.1");
        assert_eq!(config.port, 8080);
        assert!(config.admin_emails.is_empty());
    }

    /// Parses the shape the deployed `config.yaml` uses, so a schema change
    /// that would silently fall back to defaults fails here instead.
    #[test]
    fn loads_scene_control_erv_config() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let config_path = temp_dir.path().join("config.yaml");
        fs::write(
            &config_path,
            r#"
erv:
  type: "tuya"
  active_control_enabled: true
  device_id: "erv-device"
  local_key: "erv-key"
  ip: "192.0.2.59"
  smart_life_home_id: "8171319"
  off_scene_id: "off-scene"
  quiet_scene_id: "quiet-scene"
  medium_scene_id: "medium-scene"
  turbo_scene_id: "turbo-scene"
  quiet_negative_pressure_scene_id: "quiet-np-scene"
  medium_negative_pressure_scene_id: "medium-np-scene"
  turbo_negative_pressure_scene_id: "turbo-np-scene"
  control_mode: "scene"
  local_readback_enabled: true
  local_write_fallback_enabled: true
smart_life:
  client_id: "HA_custom_client"
"#,
        )
        .expect("write config");

        let config = AppConfig::load_with_env(&config_path, |key| match key {
            "OFFICE_AUTOMATE_ROOT" => Some(temp_dir.path().display().to_string()),
            _ => None,
        })
        .expect("load config");

        assert_eq!(config.erv.control_mode, ErvControlMode::Scene);
        assert!(config.erv.scene_configured());
        assert!(config.erv.local_tuya_configured());
        assert!(config.erv.scene_control_selected());
        assert!(config.erv.local_readback_active());
        assert!(config.erv.local_write_fallback_enabled);
        assert_eq!(config.erv.smart_life_home_id(), Some("8171319"));
        assert_eq!(config.smart_life.client_id, "HA_custom_client");
    }

    /// An env-configured scene deployment must be able to supply the whole
    /// matrix. A partial set would look like env configuration works while
    /// every write failed on a missing scene.
    #[test]
    fn env_overrides_cover_the_whole_erv_scene_matrix() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let config_path = temp_dir.path().join("config.yaml");
        fs::write(&config_path, "erv:\n  type: \"tuya\"\n").expect("write config");

        let config = AppConfig::load_with_env(&config_path, |key| match key {
            "OFFICE_AUTOMATE_ROOT" => Some(temp_dir.path().display().to_string()),
            "OFFICE_AUTOMATE_ERV_SMART_LIFE_HOME_ID" => Some("env-home".to_string()),
            "OFFICE_AUTOMATE_ERV_OFF_SCENE_ID" => Some("env-off".to_string()),
            "OFFICE_AUTOMATE_ERV_QUIET_SCENE_ID" => Some("env-quiet".to_string()),
            "OFFICE_AUTOMATE_ERV_MEDIUM_SCENE_ID" => Some("env-medium".to_string()),
            "OFFICE_AUTOMATE_ERV_TURBO_SCENE_ID" => Some("env-turbo".to_string()),
            "OFFICE_AUTOMATE_ERV_QUIET_NEGATIVE_PRESSURE_SCENE_ID" => {
                Some("env-quiet-np".to_string())
            }
            "OFFICE_AUTOMATE_ERV_MEDIUM_NEGATIVE_PRESSURE_SCENE_ID" => {
                Some("env-medium-np".to_string())
            }
            "OFFICE_AUTOMATE_ERV_TURBO_NEGATIVE_PRESSURE_SCENE_ID" => {
                Some("env-turbo-np".to_string())
            }
            _ => None,
        })
        .expect("load config");

        assert!(
            config.erv.scene_configured(),
            "an env-only scene deployment could not be configured"
        );
        assert_eq!(config.erv.smart_life_home_id(), Some("env-home"));
        assert_eq!(config.erv.off_scene_id.as_deref(), Some("env-off"));
        assert_eq!(config.erv.quiet_scene_id.as_deref(), Some("env-quiet"));
        assert_eq!(config.erv.medium_scene_id.as_deref(), Some("env-medium"));
        assert_eq!(config.erv.turbo_scene_id.as_deref(), Some("env-turbo"));
        assert_eq!(
            config.erv.quiet_negative_pressure_scene_id.as_deref(),
            Some("env-quiet-np")
        );
        assert_eq!(
            config.erv.medium_negative_pressure_scene_id.as_deref(),
            Some("env-medium-np")
        );
        assert_eq!(
            config.erv.turbo_negative_pressure_scene_id.as_deref(),
            Some("env-turbo-np")
        );
    }

    /// The server and `scripts/refresh-erv-key.py` must resolve the client id
    /// identically, including how they treat padded and blank env values --
    /// disagreeing means one authorizes with a different app key than the
    /// other signs with.
    #[test]
    fn smart_life_client_id_env_is_trimmed_and_blank_is_ignored() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let config_path = temp_dir.path().join("config.yaml");
        fs::write(&config_path, "smart_life:\n  client_id: \"HA_from_yaml\"\n")
            .expect("write config");

        let load = |client_id: Option<&str>| {
            AppConfig::load_with_env(&config_path, |key| match key {
                "OFFICE_AUTOMATE_ROOT" => Some(temp_dir.path().display().to_string()),
                "OFFICE_AUTOMATE_SMART_LIFE_CLIENT_ID" => client_id.map(str::to_string),
                _ => None,
            })
            .expect("load config")
            .smart_life
            .client_id
        };

        assert_eq!(load(None), "HA_from_yaml");
        assert_eq!(load(Some("  HA_from_env  ")), "HA_from_env");
        assert_eq!(load(Some("   ")), "HA_from_yaml");
        assert_eq!(load(Some("")), "HA_from_yaml");
    }

    /// The intended defaults live in code, not only in the deployed YAML.
    #[test]
    fn erv_defaults_to_scene_control_with_local_readback_and_fallback() {
        let config = ErvConfig::default();

        assert_eq!(config.control_mode, ErvControlMode::Scene);
        assert!(config.local_readback_enabled);
        assert!(config.local_write_fallback_enabled);
        // No scenes configured yet, so nothing claims to be able to control it.
        assert!(!config.scene_configured());
        assert!(!config.is_configured());
        assert_eq!(
            SmartLifeConfig::default().client_id,
            crate::smart_life::DEFAULT_CLIENT_ID
        );
    }

    #[test]
    fn loads_config_and_applies_environment_overrides() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let config_path = temp_dir.path().join("config.yaml");
        fs::write(
            &config_path,
            r#"
orchestrator:
  host: "127.0.0.1"
  port: 9001
presence:
  poll_interval_seconds: 7
room_mode:
  renovation: false
  climate_automation_enabled: true
  contact_sensors_enabled: true
  air_quality_sensors_enabled: true
telemetry:
  repos:
    - "/yaml/repo"
qingping:
  mqtt_broker: "legacy-broker"
  mqtt_port: 1883
  device_mac: "AA:BB:CC:DD:EE:FF"
  report_interval: 30
yolink:
  uaid: "yaml-uaid"
  secret_key: "yaml-secret"
mitsubishi:
  username: "yaml-kumo-user"
  password: "yaml-kumo-pass"
  device_serial: "yaml-kumo-serial"
erv:
  type: "tuya"
  ip: "192.0.2.10"
  device_id: "yaml-erv-device"
  local_key: "yaml-erv-key"
thresholds:
  hvac_heat_on_temp_f: 70
  hvac_heat_off_temp_f: 74
  hvac_cool_setpoint_f: 77
  hvac_cool_off_temp_f: 79
  hvac_cool_on_temp_f: 82
  expected_occupancy_start: "08:30"
  expected_occupancy_end: "18:45"
"#,
        )
        .expect("write config");

        let config = AppConfig::load_with_env(&config_path, |key| match key {
            "OFFICE_AUTOMATE_ROOT" => Some(temp_dir.path().join("root").display().to_string()),
            "OFFICE_AUTOMATE_DATA_DIR" => Some(temp_dir.path().join("db").display().to_string()),
            "OFFICE_AUTOMATE_MQTT_HOST" => Some("rust-broker".to_string()),
            "OFFICE_AUTOMATE_MQTT_PORT" => Some("2883".to_string()),
            "OFFICE_AUTOMATE_YOLINK_UAID" => Some("env-uaid".to_string()),
            "OFFICE_AUTOMATE_YOLINK_SECRET_KEY" => Some("env-secret".to_string()),
            "OFFICE_AUTOMATE_KUMO_USERNAME" => Some("env-kumo-user".to_string()),
            "OFFICE_AUTOMATE_KUMO_PASSWORD" => Some("env-kumo-pass".to_string()),
            "OFFICE_AUTOMATE_KUMO_DEVICE_SERIAL" => Some("env-kumo-serial".to_string()),
            "OFFICE_AUTOMATE_KUMO_BASE_URL" => Some("https://kumo.example.test".to_string()),
            "OFFICE_AUTOMATE_KUMO_ACTIVE_CONTROL_ENABLED" => Some("true".to_string()),
            "OFFICE_AUTOMATE_ERV_IP" => Some("192.0.2.11".to_string()),
            "OFFICE_AUTOMATE_ERV_DEVICE_ID" => Some("env-erv-device".to_string()),
            "OFFICE_AUTOMATE_ERV_LOCAL_KEY" => Some("env-erv-key".to_string()),
            "OFFICE_AUTOMATE_ERV_ACTIVE_CONTROL_ENABLED" => Some("true".to_string()),
            "OFFICE_AUTOMATE_RENOVATION_MODE" => Some("true".to_string()),
            "OFFICE_AUTOMATE_CLIMATE_AUTOMATION_ENABLED" => Some("false".to_string()),
            "OFFICE_AUTOMATE_CONTACT_SENSORS_ENABLED" => Some("false".to_string()),
            "OFFICE_AUTOMATE_AIR_QUALITY_SENSORS_ENABLED" => Some("false".to_string()),
            "OFFICE_AUTOMATE_PRESENCE_ENABLED" => Some("true".to_string()),
            "OFFICE_AUTOMATE_PRESENCE_COMMAND_TIMEOUT_SECONDS" => Some("3".to_string()),
            "OFFICE_AUTOMATE_TELEMETRY_REPOS" => Some("/env/repo-a,/env/repo-b".to_string()),
            "OFFICE_AUTOMATE_TOOL_USAGE_DB" => Some(
                temp_dir
                    .path()
                    .join("tool_usage.sqlite")
                    .display()
                    .to_string(),
            ),
            "OFFICE_AUTOMATE_SESSION_TOOL_USAGE_DB" => Some(
                temp_dir
                    .path()
                    .join("session_tool_usage.sqlite")
                    .display()
                    .to_string(),
            ),
            "OFFICE_AUTOMATE_CODEX_EVENTS_DB" => Some(
                temp_dir
                    .path()
                    .join("codex_events.sqlite")
                    .display()
                    .to_string(),
            ),
            "OFFICE_AUTOMATE_SESSION_MANAGER_SESSIONS" => {
                Some(temp_dir.path().join("sessions.json").display().to_string())
            }
            "OFFICE_AUTOMATE_TELEMETRY_DB" => Some(
                temp_dir
                    .path()
                    .join("telemetry.sqlite")
                    .display()
                    .to_string(),
            ),
            "OFFICE_AUTOMATE_ENGRAM_DB" => {
                Some(temp_dir.path().join("engram.sqlite").display().to_string())
            }
            "OFFICE_AUTOMATE_ENGRAM_REGISTRY" => {
                Some(temp_dir.path().join("registry.md").display().to_string())
            }
            "OFFICE_AUTOMATE_TELEMETRY_DAYS" => Some("14".to_string()),
            "OFFICE_AUTOMATE_PUBLIC_URL" => Some("https://office.example.com".to_string()),
            "OFFICE_AUTOMATE_CONTROLLER_IPC_TOKEN" => Some("edge-ipc-token".to_string()),
            "OFFICE_AUTOMATE_CLOUDFLARE_ACCESS_JWT_AUDIENCE" => Some("access-aud".to_string()),
            "OFFICE_AUTOMATE_ADMIN_EMAILS" => {
                Some("rajesh@example.com,ops@example.com".to_string())
            }
            _ => None,
        })
        .expect("load config");

        assert_eq!(config.orchestrator.host, "127.0.0.1");
        assert_eq!(config.orchestrator.port, 9001);
        assert!(config.room_mode.renovation);
        assert!(!config.room_mode.climate_automation_enabled);
        assert!(!config.room_mode.contact_sensors_enabled);
        assert!(!config.room_mode.air_quality_sensors_enabled);
        assert!(config.presence.enabled);
        assert_eq!(config.presence.poll_interval_seconds, 7);
        assert_eq!(config.presence.command_timeout_seconds, 3);
        assert_eq!(
            config.telemetry.repos,
            vec![PathBuf::from("/env/repo-a"), PathBuf::from("/env/repo-b")]
        );
        assert_eq!(config.telemetry.days, 14);
        assert_eq!(config.qingping.mqtt_broker, "rust-broker");
        assert_eq!(config.qingping.mqtt_port, 2883);
        assert_eq!(config.yolink.uaid, "env-uaid");
        assert_eq!(config.yolink.secret_key, "env-secret");
        assert_eq!(config.yolink.http_url, "https://api.yosmart.com");
        assert_eq!(config.yolink.mqtt_host, "api.yosmart.com");
        assert_eq!(config.yolink.mqtt_port, 8003);
        assert_eq!(config.yolink.reconnect_delay_seconds, 5);
        assert!(config.yolink.is_configured());
        assert_eq!(config.mitsubishi.device_type, "kumo");
        assert_eq!(config.mitsubishi.username.as_deref(), Some("env-kumo-user"));
        assert_eq!(config.mitsubishi.password.as_deref(), Some("env-kumo-pass"));
        assert_eq!(
            config.mitsubishi.device_serial.as_deref(),
            Some("env-kumo-serial")
        );
        assert_eq!(config.mitsubishi.base_url, "https://kumo.example.test");
        assert!(config.mitsubishi.active_control_enabled);
        assert_eq!(config.mitsubishi.poll_interval_seconds, 600);
        assert!(config.mitsubishi.is_configured());
        assert_eq!(config.erv.device_type, "tuya");
        assert_eq!(config.erv.ip, "192.0.2.11");
        assert_eq!(config.erv.device_id, "env-erv-device");
        assert_eq!(config.erv.local_key, "env-erv-key");
        assert!(config.erv.active_control_enabled);
        assert_eq!(config.erv.version, "3.4");
        assert_eq!(config.erv.port, 6668);
        assert!(config.erv.is_configured());
        assert_eq!(config.runtime.mqtt_host, "rust-broker");
        assert_eq!(config.runtime.mqtt_port, 2883);
        assert_eq!(config.runtime.data_dir, temp_dir.path().join("db"));
        assert_eq!(
            config.runtime.database_path,
            temp_dir.path().join("db").join("office_climate.db")
        );
        assert_eq!(
            config.runtime.frontend_dist,
            temp_dir.path().join("root").join("frontend").join("dist")
        );
        assert_eq!(
            config.runtime.artifacts_dir,
            temp_dir.path().join("db").join("apps")
        );
        assert_eq!(
            config.runtime.tool_usage_db_path,
            temp_dir.path().join("tool_usage.sqlite")
        );
        assert_eq!(
            config.runtime.session_tool_usage_db_path,
            temp_dir.path().join("session_tool_usage.sqlite")
        );
        assert_eq!(
            config.telemetry.codex_events_db,
            Some(temp_dir.path().join("codex_events.sqlite"))
        );
        assert_eq!(
            config.telemetry.session_manager_sessions,
            Some(temp_dir.path().join("sessions.json"))
        );
        assert_eq!(
            config.runtime.telemetry_db_path,
            temp_dir.path().join("telemetry.sqlite")
        );
        assert_eq!(
            config.runtime.engram_db_path,
            temp_dir.path().join("engram.sqlite")
        );
        assert_eq!(
            config.runtime.engram_registry_path,
            temp_dir.path().join("registry.md")
        );
        assert_eq!(
            config.runtime.legacy_apk_path,
            temp_dir.path().join("db").join("app-debug.apk")
        );
        assert_eq!(
            config.runtime.public_url.as_deref(),
            Some("https://office.example.com")
        );
        assert_eq!(
            config.orchestrator.controller_ipc_token.as_deref(),
            Some("edge-ipc-token")
        );
        assert_eq!(
            config.cloudflare_access.access_jwt_audience(),
            Some("access-aud")
        );
        assert_eq!(
            config.orchestrator.admin_emails,
            vec!["rajesh@example.com", "ops@example.com"]
        );
        assert_eq!(config.thresholds.hvac_heat_on_temp_f, 70);
        assert_eq!(config.thresholds.hvac_cool_setpoint_f, 77);
        assert_eq!(config.thresholds.hvac_cool_on_temp_f, 82);
        assert_eq!(config.thresholds.expected_occupancy_start, "08:30");
        assert_eq!(config.thresholds.expected_occupancy_end, "18:45");
    }

    #[test]
    fn cloudflare_access_jwt_audience_ignores_blank_values() {
        let config = CloudflareAccessConfig {
            jwt_audience: Some("  ".to_string()),
            ..CloudflareAccessConfig::default()
        };

        assert_eq!(config.access_jwt_audience(), None);

        let config = CloudflareAccessConfig {
            jwt_audience: Some(" aud-tag ".to_string()),
            ..CloudflareAccessConfig::default()
        };

        assert_eq!(config.access_jwt_audience(), Some("aud-tag"));
    }

    #[test]
    fn expands_home_relative_telemetry_repo_paths() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let home_dir = temp_dir.path().join("home");
        let config_path = temp_dir.path().join("config.yaml");
        fs::write(
            &config_path,
            r#"
telemetry:
  repos:
    - "~/Desktop/automation/office-automate"
  codex_events_db: "~/.local/share/claude-sessions/codex_events.db"
  session_manager_sessions: "~/.local/share/claude-sessions/sessions.json"
"#,
        )
        .expect("write config");

        let config = AppConfig::load_with_env(&config_path, |key| match key {
            "HOME" => Some(home_dir.display().to_string()),
            _ => None,
        })
        .expect("load config");

        assert_eq!(
            config.telemetry.repos,
            vec![home_dir.join("Desktop/automation/office-automate")]
        );
        assert_eq!(
            config.runtime.session_tool_usage_db_path,
            home_dir
                .join(".local")
                .join("share")
                .join("claude-sessions")
                .join("tool_usage.db")
        );
        assert_eq!(
            config.telemetry.codex_events_db,
            Some(
                home_dir
                    .join(".local")
                    .join("share")
                    .join("claude-sessions")
                    .join("codex_events.db")
            )
        );
        assert_eq!(
            config.telemetry.session_manager_sessions,
            Some(
                home_dir
                    .join(".local")
                    .join("share")
                    .join("claude-sessions")
                    .join("sessions.json")
            )
        );
        assert_eq!(
            config.runtime.tool_usage_db_path,
            std::env::current_dir()
                .expect("current dir")
                .join("data")
                .join("tool_usage.db")
        );

        let config = AppConfig::load_with_env(&config_path, |key| match key {
            "HOME" => Some(home_dir.display().to_string()),
            "OFFICE_AUTOMATE_TELEMETRY_REPOS" => Some("~/repo-a,/absolute/repo-b".to_string()),
            _ => None,
        })
        .expect("load config");

        assert_eq!(
            config.telemetry.repos,
            vec![home_dir.join("repo-a"), PathBuf::from("/absolute/repo-b")]
        );
    }

    #[test]
    fn explicit_tool_usage_db_applies_to_session_telemetry_unless_split() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let home_dir = temp_dir.path().join("home");
        let config_path = temp_dir.path().join("config.yaml");
        fs::write(&config_path, "telemetry: {}\n").expect("write config");

        let shared_tool_db = home_dir.join("shared-tool-usage.db");
        let config = AppConfig::load_with_env(&config_path, |key| match key {
            "HOME" => Some(home_dir.display().to_string()),
            "OFFICE_AUTOMATE_TOOL_USAGE_DB" => Some("~/shared-tool-usage.db".to_string()),
            _ => None,
        })
        .expect("load config");

        assert_eq!(config.runtime.tool_usage_db_path, shared_tool_db);
        assert_eq!(config.runtime.session_tool_usage_db_path, shared_tool_db);

        let split_session_db = home_dir.join("claude-tool-usage.db");
        let config = AppConfig::load_with_env(&config_path, |key| match key {
            "HOME" => Some(home_dir.display().to_string()),
            "OFFICE_AUTOMATE_TOOL_USAGE_DB" => Some("~/shared-tool-usage.db".to_string()),
            "OFFICE_AUTOMATE_SESSION_TOOL_USAGE_DB" => Some("~/claude-tool-usage.db".to_string()),
            _ => None,
        })
        .expect("load config");

        assert_eq!(config.runtime.tool_usage_db_path, shared_tool_db);
        assert_eq!(config.runtime.session_tool_usage_db_path, split_session_db);
    }
}
