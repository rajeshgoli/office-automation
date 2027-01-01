//! The house garage door, through a ratgdo board on the opener's wall-button
//! terminals running ESPHome with MQTT to the OA broker.
//!
//! The board publishes its state under `home.garage.topic_prefix` the way
//! ESPHome's MQTT component names entities (`cover/door/state`,
//! `binary_sensor/obstruction/state`, `status`, ...) and takes `OPEN`,
//! `CLOSE` and `STOP` on `cover/door/command`.
//!
//! Commands come only from the apps, never from automation. The opener's own
//! obstruction sensors stay the authority on whether a closing door stops.

use std::{
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS};
use serde::Serialize;
use serde_json::Value;
use tokio::{task::JoinHandle, time};

/// Commands closer together than this are refused, so a double tap or a
/// retry loop cannot reverse the door mid-travel.
pub const MIN_COMMAND_INTERVAL: Duration = Duration::from_secs(3);

/// A command that brings the door down was sent without the user having
/// confirmed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfirmNeeded;

impl std::fmt::Display for ConfirmNeeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("bringing the door down needs confirm: true")
    }
}

impl std::error::Error for ConfirmNeeded {}

/// The garage door as the apps show it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GarageDoor {
    pub name: String,
    /// The board is connected to the broker (its MQTT last will says when
    /// it drops off).
    pub online: bool,
    /// `open`, `closed`, `opening`, `closing` or `stopped`; absent until the
    /// board reports.
    pub state: Option<String>,
    /// Unix seconds `state` last changed, since the server started.
    pub state_changed_at: Option<f64>,
    /// 0 (closed) to 100 (open).
    pub position: Option<i64>,
    /// Something is breaking the opener's safety beam.
    pub obstruction: Option<bool>,
    pub light: Option<bool>,
    /// The opener's motion sensor (in its wall button) sees someone.
    pub motion: Option<bool>,
    /// The opener ignores its wireless remotes (car buttons, keypad).
    pub remotes_locked: Option<bool>,
    /// Times the door has opened, as the opener counts it.
    pub openings: Option<i64>,
    /// How long a full open and close take, as the board measured them.
    pub opening_seconds: Option<f64>,
    pub closing_seconds: Option<f64>,
    /// Unix seconds of the last state the board sent.
    pub updated_at: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GarageAction {
    Open,
    Close,
    Stop,
    /// Move the door to this percentage open, 0 to 100.
    Position(i64),
    Light(bool),
    LockRemotes(bool),
}

impl GarageAction {
    /// What the command log calls it.
    pub fn describe(self) -> String {
        match self {
            Self::Open => "open".to_string(),
            Self::Close => "close".to_string(),
            Self::Stop => "stop".to_string(),
            Self::Position(percent) => format!("open to {percent}%"),
            Self::Light(on) => format!("light {}", if on { "on" } else { "off" }),
            Self::LockRemotes(true) => "lock remotes".to_string(),
            Self::LockRemotes(false) => "unlock remotes".to_string(),
        }
    }

    /// The ESPHome entity topic (under the prefix) and payload.
    fn message(self) -> (&'static str, String) {
        match self {
            Self::Open => ("cover/door/command", "OPEN".to_string()),
            Self::Close => ("cover/door/command", "CLOSE".to_string()),
            Self::Stop => ("cover/door/command", "STOP".to_string()),
            Self::Position(percent) => ("cover/door/position/command", percent.to_string()),
            Self::Light(on) => (
                "light/light/command",
                format!(r#"{{"state":"{}"}}"#, if on { "ON" } else { "OFF" }),
            ),
            Self::LockRemotes(locked) => (
                "lock/lock_remotes/command",
                if locked { "LOCK" } else { "UNLOCK" }.to_string(),
            ),
        }
    }
}

pub struct Garage {
    prefix: String,
    door: RwLock<GarageDoor>,
    client: Mutex<Option<AsyncClient>>,
    last_command: Mutex<Option<Instant>>,
}

impl Garage {
    pub fn new(name: &str, topic_prefix: &str) -> Self {
        Self {
            prefix: topic_prefix.trim().trim_end_matches('/').to_string(),
            door: RwLock::new(GarageDoor {
                name: name.to_string(),
                ..GarageDoor::default()
            }),
            client: Mutex::new(None),
            last_command: Mutex::new(None),
        }
    }

    /// The connection to the broker dropped: nothing can reach the board
    /// until it is back, and its state is unknown meanwhile.
    fn disconnected(&self) {
        *self.client.lock().expect("garage lock") = None;
        self.door.write().expect("garage lock").online = false;
    }

    pub fn door(&self) -> GarageDoor {
        self.door.read().expect("garage lock").clone()
    }

    /// Whether `action` brings the door down, so the apps must have asked
    /// first: closing, or moving to a position below where it is (or from
    /// an unknown position).
    pub fn lowers_door(&self, action: GarageAction) -> bool {
        match action {
            GarageAction::Close => true,
            GarageAction::Position(percent) => {
                self.door().position.is_none_or(|current| percent < current)
            }
            _ => false,
        }
    }

    /// Applies one message the board just published. Topics it does not know
    /// are ignored.
    pub fn apply(&self, topic: &str, payload: &[u8], now: f64) {
        self.apply_message(topic, payload, false, now);
    }

    /// Applies one message from the broker. A retained message is the
    /// board's last word, possibly from before it went away, so only its
    /// availability topic says whether it is up; a live state message means
    /// it is.
    pub fn apply_message(&self, topic: &str, payload: &[u8], retained: bool, now: f64) {
        let Some(entity) = topic
            .strip_prefix(&self.prefix)
            .and_then(|rest| rest.strip_prefix('/'))
        else {
            return;
        };
        let text = String::from_utf8_lossy(payload);
        let text = text.trim();
        let mut door = self.door.write().expect("garage lock");
        match entity {
            "status" => {
                door.online = text == "online";
                return;
            }
            "cover/door/state" => {
                let state = text.to_ascii_lowercase();
                if door.state.as_deref() != Some(state.as_str()) {
                    // The first state after a restart is not a change.
                    if door.state.is_some() {
                        door.state_changed_at = Some(now);
                    }
                    door.state = Some(state);
                }
            }
            "cover/door/position/state" => {
                door.position = text.parse::<f64>().ok().map(|value| value.round() as i64);
            }
            "binary_sensor/obstruction/state" => door.obstruction = on_off(text),
            "binary_sensor/motion/state" => door.motion = on_off(text),
            "lock/lock_remotes/state" => {
                door.remotes_locked = match text {
                    "LOCKED" => Some(true),
                    "UNLOCKED" => Some(false),
                    _ => None,
                };
            }
            "sensor/openings/state" => {
                door.openings = text.parse::<f64>().ok().map(|value| value.round() as i64);
            }
            "number/opening_duration/state" => door.opening_seconds = text.parse().ok(),
            "number/closing_duration/state" => door.closing_seconds = text.parse().ok(),
            "light/light/state" => {
                door.light = serde_json::from_str::<Value>(text)
                    .ok()
                    .and_then(|value| value.get("state")?.as_str().and_then(on_off));
            }
            _ => return,
        }
        // A live state message means the board is up even if its `online`
        // came before the server subscribed.
        if !retained {
            door.online = true;
        }
        door.updated_at = Some(now);
    }

    /// Sends a command to the opener. Refuses any while the board is
    /// offline, and one that brings the door down sooner than
    /// `MIN_COMMAND_INTERVAL` after the last command (a double tap). Open,
    /// stop and raising the door always go through, so the door can be
    /// stopped or reversed the moment a close looks wrong.
    pub async fn command(&self, action: GarageAction) -> Result<()> {
        if let GarageAction::Position(percent) = action
            && !(0..=100).contains(&percent)
        {
            bail!("the door's position must be 0 to 100");
        }
        if !self.door().online {
            bail!("the garage door controller is offline");
        }
        let lowers = self.lowers_door(action);
        {
            let mut last = self.last_command.lock().expect("garage lock");
            if lowers && last.is_some_and(|at| at.elapsed() < MIN_COMMAND_INTERVAL) {
                bail!("wait a moment before sending the garage another command");
            }
            *last = Some(Instant::now());
        }
        let client = self
            .client
            .lock()
            .expect("garage lock")
            .clone()
            .ok_or_else(|| anyhow!("not connected to the MQTT broker yet"))?;
        let (entity, payload) = action.message();
        client
            .publish(
                format!("{}/{entity}", self.prefix),
                QoS::AtLeastOnce,
                false,
                payload,
            )
            .await
            .context("failed to send the garage command")
    }
}

fn on_off(text: &str) -> Option<bool> {
    match text {
        "ON" => Some(true),
        "OFF" => Some(false),
        _ => None,
    }
}

fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs_f64())
        .unwrap_or_default()
}

mod tls;

const CLIENT_ID: &str = "office-automate-garage";

fn legacy_options(host: &str, port: u16, credentials: Option<(String, String)>) -> MqttOptions {
    let host = match host.trim() {
        "" | "0.0.0.0" => "127.0.0.1",
        other => other,
    };
    let mut options = MqttOptions::new(CLIENT_ID, (host, port));
    if let Some((username, password)) = credentials {
        options.set_credentials(username, password);
    }
    options
}

/// Listen to the original shared broker.
pub fn start(
    garage: Arc<Garage>,
    host: &str,
    port: u16,
    credentials: Option<(String, String)>,
) -> JoinHandle<()> {
    tokio::spawn(listen(garage, legacy_options(host, port, credentials)))
}

pub(crate) fn start_configured(
    garage: Arc<Garage>,
    host: &str,
    port: u16,
    credentials: Option<(String, String)>,
    tls: Option<&crate::config::GarageMqttTls>,
) -> JoinHandle<()> {
    let Some(tls) = tls else {
        return start(garage, host, port, credentials);
    };
    let legacy = tls
        .stage_only
        .then(|| legacy_options(host, port, credentials));
    let listener = tls::Listener::load(tls, port);
    tokio::spawn(run_tls(garage, listener, legacy))
}

// In staging, the TLS broker has no link to the app. Once active, even a
// failure to load keys or bind the listener must never select the old broker.
async fn run_tls(
    garage: Arc<Garage>,
    listener: Result<tls::Listener>,
    legacy: Option<MqttOptions>,
) {
    if let Some(legacy) = legacy {
        tracing::info!("garage: staging TLS listener, app still uses the legacy broker");
        tokio::join!(
            async {
                let staged = async { listener?.serve(&garage.prefix).await };
                if let Err(error) = staged.await {
                    tracing::error!("garage: TLS staging failed: {error:#}");
                }
            },
            listen(garage.clone(), legacy)
        );
        return;
    }
    let result = async {
        let listener = listener?;
        let options = listener.options();
        tokio::select! {
            biased;
            result = listener.serve(&garage.prefix) => result,
            _ = listen(garage.clone(), options) => bail!("garage MQTT client stopped"),
        }
    }
    .await;
    garage.disconnected();
    if let Err(error) = result {
        tracing::error!("garage: TLS unavailable, garage offline: {error:#}");
    }
}

/// Subscribes to the board's topics, reconnecting when the broker drops.
/// Each connection gets a fresh client so no queued command can be sent
/// when the connection returns.
async fn listen(garage: Arc<Garage>, mut options: MqttOptions) {
    options.set_keep_alive(30);
    let filter = format!("{}/#", garage.prefix);
    loop {
        let (client, mut event_loop) = AsyncClient::builder(options.clone()).capacity(20).build();
        loop {
            match event_loop.poll().await {
                Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                    if let Err(error) = client.subscribe(filter.clone(), QoS::AtMostOnce).await {
                        tracing::warn!("garage: failed to subscribe to {filter}: {error:#}");
                    }
                    *garage.client.lock().expect("garage lock") = Some(client.clone());
                }
                Ok(Event::Incoming(Incoming::Publish(message))) => {
                    garage.apply_message(
                        &String::from_utf8_lossy(&message.topic),
                        &message.payload,
                        message.retain,
                        unix_now(),
                    );
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!("garage: MQTT connection lost: {error:#}");
                    garage.disconnected();
                    break;
                }
            }
        }
        // Drop this client and anything still queued on it.
        drop(event_loop);
        time::sleep(Duration::from_secs(5)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_what_the_board_publishes() {
        let garage = Garage::new("Garage", "ratgdo/garage/");
        garage.apply("ratgdo/garage/status", b"online", 1.0);
        garage.apply("ratgdo/garage/cover/door/state", b"closed", 2.0);
        garage.apply("ratgdo/garage/cover/door/position/state", b"0", 2.0);
        garage.apply("ratgdo/garage/binary_sensor/obstruction/state", b"OFF", 2.0);
        garage.apply(
            "ratgdo/garage/light/light/state",
            br#"{"color_mode":"onoff","state":"ON","color":{}}"#,
            3.0,
        );
        garage.apply("ratgdo/garage/cover/door/command", b"OPEN", 9.0);
        garage.apply("elsewhere/cover/door/state", b"open", 9.0);
        let door = garage.door();
        assert!(door.online);
        assert_eq!(door.state.as_deref(), Some("closed"));
        assert_eq!(door.position, Some(0));
        assert_eq!(door.obstruction, Some(false));
        assert_eq!(door.light, Some(true));
        assert_eq!(door.updated_at, Some(3.0));

        garage.apply("ratgdo/garage/status", b"offline", 10.0);
        assert!(!garage.door().online);
    }

    #[tokio::test]
    async fn refuses_commands_while_offline_and_too_soon() {
        let garage = Garage::new("Garage", "ratgdo/garage");
        let error = garage.command(GarageAction::Open).await.unwrap_err();
        assert!(format!("{error:#}").contains("offline"));

        garage.apply("ratgdo/garage/status", b"online", 1.0);
        // No broker client yet: the first command is refused for that, and
        // still counts against the interval.
        assert!(garage.command(GarageAction::Open).await.is_err());
        let error = garage.command(GarageAction::Close).await.unwrap_err();
        assert!(format!("{error:#}").contains("wait a moment"));
        let error = garage
            .command(GarageAction::Position(20))
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("wait a moment"));
    }

    #[tokio::test]
    async fn open_and_stop_are_never_held_back() {
        let garage = Garage::new("Garage", "ratgdo/garage");
        garage.apply("ratgdo/garage/status", b"online", 1.0);
        garage.apply("ratgdo/garage/cover/door/position/state", b"60", 1.0);
        // A close goes out (refused here only for want of a broker client)...
        let _ = garage.command(GarageAction::Close).await;
        // ...and an emergency open, stop or raise right after is not
        // refused for being too soon.
        for action in [
            GarageAction::Open,
            GarageAction::Stop,
            GarageAction::Position(80),
            GarageAction::Light(true),
        ] {
            let error = garage.command(action).await.unwrap_err();
            assert!(
                format!("{error:#}").contains("not connected"),
                "{action:?}: {error:#}"
            );
        }
    }

    #[test]
    fn retained_state_does_not_bring_an_offline_board_back() {
        let garage = Garage::new("Garage", "ratgdo/garage");
        // On resubscribe the broker replays retained messages in any order.
        garage.apply_message("ratgdo/garage/status", b"offline", true, 1.0);
        garage.apply_message("ratgdo/garage/cover/door/state", b"open", true, 1.0);
        garage.apply_message("ratgdo/garage/cover/door/position/state", b"40", true, 1.0);
        let door = garage.door();
        assert!(!door.online);
        assert_eq!(door.state.as_deref(), Some("open"));
        assert_eq!(door.position, Some(40));
        // A live message is the board talking now.
        garage.apply_message("ratgdo/garage/cover/door/state", b"closing", false, 2.0);
        assert!(garage.door().online);
    }

    #[tokio::test]
    async fn a_lost_connection_refuses_commands() {
        let garage = Garage::new("Garage", "ratgdo/garage");
        garage.apply("ratgdo/garage/status", b"online", 1.0);
        garage.disconnected();
        assert!(!garage.door().online);
        let error = garage.command(GarageAction::Open).await.unwrap_err();
        assert!(format!("{error:#}").contains("offline"));
    }

    #[test]
    fn commands_map_to_esphome_topics() {
        assert_eq!(
            GarageAction::Close.message(),
            ("cover/door/command", "CLOSE".to_string())
        );
        assert_eq!(
            GarageAction::Position(40).message(),
            ("cover/door/position/command", "40".to_string())
        );
        assert_eq!(
            GarageAction::Light(true).message(),
            ("light/light/command", r#"{"state":"ON"}"#.to_string())
        );
        assert_eq!(
            GarageAction::LockRemotes(true).message(),
            ("lock/lock_remotes/command", "LOCK".to_string())
        );
    }

    #[test]
    fn lowering_the_door_is_closing_or_moving_down() {
        let garage = Garage::new("Garage", "ratgdo/garage");
        assert!(garage.lowers_door(GarageAction::Close));
        // Position unknown: assume it might go down.
        assert!(garage.lowers_door(GarageAction::Position(50)));
        garage.apply("ratgdo/garage/cover/door/position/state", b"30", 1.0);
        assert!(garage.lowers_door(GarageAction::Position(10)));
        assert!(!garage.lowers_door(GarageAction::Position(60)));
        assert!(!garage.lowers_door(GarageAction::Open));
        assert!(!garage.lowers_door(GarageAction::Light(false)));
    }

    #[test]
    fn notes_when_the_state_changes_and_reads_the_details() {
        let garage = Garage::new("Garage", "ratgdo/garage");
        garage.apply("ratgdo/garage/cover/door/state", b"closed", 1.0);
        assert_eq!(garage.door().state_changed_at, None);
        garage.apply("ratgdo/garage/cover/door/state", b"closed", 2.0);
        garage.apply("ratgdo/garage/cover/door/state", b"opening", 3.0);
        assert_eq!(garage.door().state_changed_at, Some(3.0));
        garage.apply("ratgdo/garage/lock/lock_remotes/state", b"UNLOCKED", 4.0);
        garage.apply("ratgdo/garage/sensor/openings/state", b"16848", 4.0);
        garage.apply(
            "ratgdo/garage/number/opening_duration/state",
            b"13.200000",
            4.0,
        );
        garage.apply("ratgdo/garage/binary_sensor/motion/state", b"ON", 4.0);
        let door = garage.door();
        assert_eq!(door.remotes_locked, Some(false));
        assert_eq!(door.openings, Some(16848));
        assert_eq!(door.opening_seconds, Some(13.2));
        assert_eq!(door.motion, Some(true));
    }
}
