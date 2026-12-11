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
    /// 0 (closed) to 100 (open).
    pub position: Option<i64>,
    /// Something is breaking the opener's safety beam.
    pub obstruction: Option<bool>,
    pub light: Option<bool>,
    /// Unix seconds of the last state the board sent.
    pub updated_at: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GarageAction {
    Open,
    Close,
    Stop,
}

impl GarageAction {
    pub fn parse(action: &str) -> Option<Self> {
        match action {
            "open" => Some(Self::Open),
            "close" => Some(Self::Close),
            "stop" => Some(Self::Stop),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Close => "close",
            Self::Stop => "stop",
        }
    }

    fn payload(self) -> &'static str {
        match self {
            Self::Open => "OPEN",
            Self::Close => "CLOSE",
            Self::Stop => "STOP",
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

    pub fn door(&self) -> GarageDoor {
        self.door.read().expect("garage lock").clone()
    }

    fn command_topic(&self) -> String {
        format!("{}/cover/door/command", self.prefix)
    }

    /// Applies one message the board published. Topics it does not know are
    /// ignored.
    pub fn apply(&self, topic: &str, payload: &[u8], now: f64) {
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
            "cover/door/state" => door.state = Some(text.to_ascii_lowercase()),
            "cover/door/position/state" => {
                door.position = text.parse::<f64>().ok().map(|value| value.round() as i64);
            }
            "binary_sensor/obstruction/state" => door.obstruction = on_off(text),
            "light/light/state" => {
                door.light = serde_json::from_str::<Value>(text)
                    .ok()
                    .and_then(|value| value.get("state")?.as_str().and_then(on_off));
            }
            _ => return,
        }
        // A state message means the board is up even if its `online` came
        // before the server subscribed.
        door.online = true;
        door.updated_at = Some(now);
    }

    /// Sends a command to the opener. Refuses one sooner than
    /// `MIN_COMMAND_INTERVAL` after the last, and any while the board is
    /// offline.
    pub async fn command(&self, action: GarageAction) -> Result<()> {
        if !self.door().online {
            bail!("the garage door controller is offline");
        }
        {
            let mut last = self.last_command.lock().expect("garage lock");
            if last.is_some_and(|at| at.elapsed() < MIN_COMMAND_INTERVAL) {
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
        client
            .publish(
                self.command_topic(),
                QoS::AtLeastOnce,
                false,
                action.payload(),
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

/// Subscribes to the board's topics on the local broker and keeps the door
/// state current, reconnecting when the broker drops.
pub fn start(garage: Arc<Garage>, host: &str, port: u16) -> JoinHandle<()> {
    // The broker listens on every interface; connect to it locally.
    let host = match host.trim() {
        "" | "0.0.0.0" => "127.0.0.1".to_string(),
        other => other.to_string(),
    };
    tokio::spawn(async move {
        let mut options = MqttOptions::new("office-automate-garage", (host.as_str(), port));
        options.set_keep_alive(30);
        let (client, mut event_loop) = AsyncClient::builder(options).capacity(20).build();
        *garage.client.lock().expect("garage lock") = Some(client.clone());
        let filter = format!("{}/#", garage.prefix);
        loop {
            match event_loop.poll().await {
                Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                    if let Err(error) = client.subscribe(filter.clone(), QoS::AtMostOnce).await {
                        tracing::warn!("garage: failed to subscribe to {filter}: {error:#}");
                    }
                }
                Ok(Event::Incoming(Incoming::Publish(message))) => {
                    garage.apply(
                        &String::from_utf8_lossy(&message.topic),
                        &message.payload,
                        unix_now(),
                    );
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!("garage: MQTT connection lost: {error:#}");
                    time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    })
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
    }

    #[test]
    fn parses_actions() {
        assert_eq!(GarageAction::parse("close"), Some(GarageAction::Close));
        assert_eq!(GarageAction::parse("toggle"), None);
        assert_eq!(GarageAction::Close.payload(), "CLOSE");
    }
}
