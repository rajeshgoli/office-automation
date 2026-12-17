//! Philips Home Access cloud client for the front door lock.
//!
//! Philips publishes no API. This follows what the Philips Home Access app
//! sends, as reimplemented by the Apache-2.0 Home Assistant integration
//! rjbogz/philips_home_access:
//! - log in with the account's email and password; the response holds one
//!   token per region
//! - list the account's devices, polled for lock state and battery
//! - lock and unlock: the body is signed (RSA PKCS#1 v1.5, SHA-256, over
//!   compact sorted-key JSON), then encrypted in PKCS#1 v1.5 chunks
//!
//! Philips keeps one session per account, so OA uses an account the lock is
//! shared to; logging in here signs out any phone using that account.

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use rsa::{
    Pkcs1v15Encrypt, Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey,
    pkcs1::DecodeRsaPrivateKey,
    pkcs8::{DecodePrivateKey, DecodePublicKey},
    traits::PublicKeyParts,
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;

use crate::config::PhilipsHomeAccessConfig;

const LOGIN_URL: &str = "https://user-oneness.juziwulian.com/homeaccess/oauth/login";
const DEVICE_LIST_URL: &str = "https://api.idlespacetech.com/homeaccess/device/list";
const LOCK_URL: &str = "https://api.idlespacetech.com/v3/device/close-device";
const UNLOCK_URL: &str = "https://api.idlespacetech.com/v3/device/open-device";
const APP_VERSION: &str = "4.11.0";
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// What the cloud last heard from the lock.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LockStatus {
    pub name: String,
    pub model: Option<String>,
    /// `openStatus`: 1 is locked. Anything else is reported as unlocked only
    /// when it is 0; other values stay unknown.
    pub locked: Option<bool>,
    /// `openStatus` as sent.
    #[serde(skip)]
    pub open_status: Option<i64>,
    /// Unix seconds of the last lock state change.
    pub state_changed_at: Option<i64>,
    pub battery_percent: Option<i64>,
    pub online: bool,
    pub rssi_dbm: Option<i64>,
    pub auto_lock: bool,
    /// Device id used for commands; never sent to the browser.
    #[serde(skip)]
    pub esn: String,
    /// Set for a lock behind a Philips gateway, which this client does not
    /// drive.
    #[serde(skip)]
    pub gateway: bool,
}

#[derive(Clone)]
struct Session {
    token: String,
    uid: String,
}

pub struct PhilipsClient {
    http: reqwest::Client,
    config: PhilipsHomeAccessConfig,
    sign_key: RsaPrivateKey,
    encrypt_key: RsaPublicKey,
    session: AsyncMutex<Option<Session>>,
}

impl PhilipsClient {
    pub fn new(config: &PhilipsHomeAccessConfig) -> Result<Self> {
        if !config.is_configured() {
            bail!("philips_home_access needs username, password and the app keys");
        }
        let sign_key = parse_private_key_pem(&config.sign_key_pem)
            .context("philips_home_access.sign_key_pem is not an RSA private key")?;
        let encrypt_der = decode_hex(config.encrypt_key_hex.trim())
            .context("philips_home_access.encrypt_key_hex is not hex")?;
        let encrypt_key = RsaPublicKey::from_public_key_der(&encrypt_der)
            .context("philips_home_access.encrypt_key_hex is not an RSA public key")?;
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .context("failed to build Philips HTTP client")?;
        Ok(Self {
            http,
            config: config.clone(),
            sign_key,
            encrypt_key,
            session: AsyncMutex::new(None),
        })
    }

    /// The configured lock's current status.
    pub async fn lock_status(&self) -> Result<LockStatus> {
        let devices = self
            .with_session(|session| self.list_devices(session))
            .await?;
        select_lock(&devices, &self.config.lock_name)
            .ok_or_else(|| anyhow!("no lock on the Philips account matches"))
    }

    /// Locks (`true`) or unlocks (`false`) the lock with this device id.
    pub async fn set_locked(&self, esn: &str, locked: bool) -> Result<()> {
        self.with_session(|session| self.send_lock_command(session, esn, locked))
            .await
    }

    /// Runs a call with the current session, logging in first if there is
    /// none, and once more if the call fails with the session it had.
    async fn with_session<T, F, Fut>(&self, call: F) -> Result<T>
    where
        F: Fn(Session) -> Fut,
        Fut: std::future::Future<Output = Result<T, CallError>>,
    {
        let mut guard = self.session.lock().await;
        let had_session = guard.is_some();
        if guard.is_none() {
            *guard = Some(self.login().await?);
        }
        let session = guard.clone().expect("session set");
        match call(session).await {
            Ok(value) => Ok(value),
            Err(CallError::Session(reason)) if had_session => {
                tracing::info!("Philips session rejected ({reason}); logging in again");
                *guard = None;
                let session = self.login().await?;
                *guard = Some(session.clone());
                call(session).await.map_err(CallError::into_anyhow)
            }
            Err(error) => {
                if matches!(error, CallError::Session(_)) {
                    *guard = None;
                }
                Err(error.into_anyhow())
            }
        }
    }

    async fn login(&self) -> Result<Session> {
        let mut headers = base_headers()?;
        headers.insert("timestamp", header_value(&unix_seconds().to_string())?);
        headers.insert("token", header_value(self.config.login_token.trim())?);
        let response: Value = self
            .http
            .post(LOGIN_URL)
            .headers(headers)
            .json(&json!({
                "identifier": self.config.username.trim(),
                "credential": self.config.password,
                "areacode": "1",
            }))
            .send()
            .await
            .context("Philips login request failed")?
            .json()
            .await
            .context("Philips login returned non-JSON")?;
        if response_code(&response) != Some(200) {
            let reason = response
                .get("errCode")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            bail!("Philips login failed: {reason}");
        }
        let users = response
            .pointer("/data/users")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("Philips login response has no users"))?;
        let user = users
            .iter()
            .find(|user| user.get("code").and_then(Value::as_str) == Some(&self.config.region))
            .ok_or_else(|| anyhow!("Philips account has no {} region", self.config.region))?;
        let token = user.get("token").and_then(Value::as_str);
        let uid = user.get("uid").and_then(Value::as_str);
        match (token, uid) {
            (Some(token), Some(uid)) if !token.is_empty() && !uid.is_empty() => Ok(Session {
                token: token.to_string(),
                uid: uid.to_string(),
            }),
            _ => bail!("Philips login response has no token for the region"),
        }
    }

    async fn list_devices(&self, session: Session) -> Result<Vec<Value>, CallError> {
        let mut headers = base_headers().map_err(CallError::Other)?;
        headers.insert(
            "timestamp",
            header_value(&unix_seconds().to_string()).map_err(CallError::Other)?,
        );
        headers.insert(
            "token",
            header_value(&session.token)
                .map_err(|_| CallError::Session("bad token".to_string()))?,
        );
        let response: Value = self
            .http
            .post(DEVICE_LIST_URL)
            .headers(headers)
            .json(&json!({"uid": session.uid}))
            .send()
            .await
            .context("Philips device list request failed")
            .map_err(CallError::Other)?
            .json()
            .await
            .context("Philips device list returned non-JSON")
            .map_err(CallError::Other)?;
        match response_code(&response) {
            Some(200) => Ok(response
                .pointer("/data/wifiList")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()),
            code => Err(CallError::Session(format!(
                "device list returned code {}",
                code.map_or("none".to_string(), |code| code.to_string())
            ))),
        }
    }

    async fn send_lock_command(
        &self,
        session: Session,
        esn: &str,
        locked: bool,
    ) -> Result<(), CallError> {
        let request_ms = unix_millis();
        let body = self
            .encrypted_command_body(esn, request_ms)
            .map_err(CallError::Other)?;
        let mut headers = base_headers().map_err(CallError::Other)?;
        for (name, value) in [
            ("k-tenant", "philips"),
            ("k-version", APP_VERSION),
            ("k-language", "en_US"),
            ("k-signv", "1.0.0"),
            ("encrypt_data", "physical_encrypt_data"),
        ] {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        headers.insert(
            "timestamp",
            header_value(&request_ms.to_string()).map_err(CallError::Other)?,
        );
        headers.insert(
            "token",
            header_value(&session.token)
                .map_err(|_| CallError::Session("bad token".to_string()))?,
        );
        let url = if locked { LOCK_URL } else { UNLOCK_URL };
        let http_response = self
            .http
            .post(url)
            .headers(headers)
            .json(&body)
            .send()
            .await
            .context("Philips lock command request failed")
            .map_err(CallError::Other)?;
        let status = http_response.status();
        let response: Value = http_response
            .json()
            .await
            .with_context(|| format!("Philips lock command returned non-JSON (HTTP {status})"))
            .map_err(CallError::Other)?;
        match response_code(&response) {
            Some(200) => Ok(()),
            Some(444) | Some(401) => Err(CallError::Session("lock command".to_string())),
            code => {
                let message = response
                    .get("msg")
                    .and_then(Value::as_str)
                    .unwrap_or("no message");
                Err(CallError::Other(anyhow!(
                    "Philips refused the {} command: code {}, {message}",
                    if locked { "lock" } else { "unlock" },
                    code.map_or("none".to_string(), |code| code.to_string())
                )))
            }
        }
    }

    /// `{"encryptData": ...}` for a direct (not gateway) lock command.
    fn encrypted_command_body(&self, esn: &str, request_ms: i64) -> Result<Value> {
        let mut payload = Map::new();
        payload.insert("esn".to_string(), Value::String(esn.to_string()));
        payload.insert("userNumberId".to_string(), json!(0));
        payload.insert("reqTime".to_string(), Value::String(request_ms.to_string()));
        let signature = sign_payload(&self.sign_key, &payload)?;
        payload.insert("sign".to_string(), Value::String(signature));
        let plaintext = serde_json::to_vec(&Value::Object(payload))?;
        let ciphertext = encrypt_chunks(&self.encrypt_key, &plaintext)?;
        Ok(json!({
            "encryptData": base64::engine::general_purpose::STANDARD.encode(ciphertext)
        }))
    }
}

enum CallError {
    /// The session was refused; logging in again may fix it.
    Session(String),
    Other(anyhow::Error),
}

impl CallError {
    fn into_anyhow(self) -> anyhow::Error {
        match self {
            Self::Session(reason) => anyhow!("Philips session refused: {reason}"),
            Self::Other(error) => error,
        }
    }
}

impl From<anyhow::Error> for CallError {
    fn from(error: anyhow::Error) -> Self {
        Self::Other(error)
    }
}

/// Signature over the payload as compact JSON with sorted keys.
/// `serde_json::Map` keeps keys sorted, which is the canonical form.
fn sign_payload(key: &RsaPrivateKey, payload: &Map<String, Value>) -> Result<String> {
    let canonical = serde_json::to_vec(payload)?;
    let digest = Sha256::digest(&canonical);
    let signature = key
        .sign(Pkcs1v15Sign::new::<Sha256>(), &digest)
        .context("failed to sign Philips command")?;
    Ok(base64::engine::general_purpose::STANDARD.encode(signature))
}

fn encrypt_chunks(key: &RsaPublicKey, plaintext: &[u8]) -> Result<Vec<u8>> {
    let chunk_size = key.size() - 11;
    let mut rng = rand::thread_rng();
    let mut out = Vec::new();
    for chunk in plaintext.chunks(chunk_size) {
        out.extend(
            key.encrypt(&mut rng, Pkcs1v15Encrypt, chunk)
                .context("failed to encrypt Philips command")?,
        );
    }
    Ok(out)
}

/// The lock to show: the one whose nickname matches `lock_name`, or the
/// first lock when no name is set.
pub fn select_lock(devices: &[Value], lock_name: &str) -> Option<LockStatus> {
    let wanted = lock_name.trim();
    devices
        .iter()
        .filter(|device| device.get("deviceType").and_then(Value::as_str) == Some("LOCK"))
        .find(|device| {
            wanted.is_empty()
                || device
                    .get("lockNickname")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.trim().eq_ignore_ascii_case(wanted))
        })
        .and_then(parse_lock)
}

fn parse_lock(device: &Value) -> Option<LockStatus> {
    let esn = device.get("wifiSN").and_then(Value::as_str)?.to_string();
    let text = |name: &str| {
        device
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let number = |name: &str| loose_i64(device.get(name)?);
    Some(LockStatus {
        name: text("lockNickname").unwrap_or_else(|| "Front door".to_string()),
        model: text("productModel"),
        locked: match number("openStatus") {
            Some(1) => Some(true),
            Some(0) => Some(false),
            _ => None,
        },
        open_status: number("openStatus"),
        state_changed_at: number("openStatusTime").filter(|seconds| *seconds > 0),
        battery_percent: number("power").filter(|percent| (0..=100).contains(percent)),
        online: number("online") == Some(1),
        rssi_dbm: number("rssi"),
        auto_lock: number("autoLock") == Some(1),
        gateway: text("masterSn").is_some(),
        esn,
    })
}

/// A number the API sends as a number or as a string such as "1" or "-33dBm".
fn loose_i64(value: &Value) -> Option<i64> {
    if let Some(number) = value.as_i64() {
        return Some(number);
    }
    let text = value.as_str()?.trim();
    let end = text
        .char_indices()
        .find(|(index, character)| {
            !(character.is_ascii_digit() || (*index == 0 && *character == '-'))
        })
        .map_or(text.len(), |(index, _)| index);
    text[..end].parse().ok()
}

fn response_code(response: &Value) -> Option<i64> {
    response.get("code").and_then(loose_i64)
}

fn base_headers() -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert("reqsource", HeaderValue::from_static("app"));
    headers.insert("lang", HeaderValue::from_static("en_US"));
    headers.insert("language", HeaderValue::from_static("en_US"));
    Ok(headers)
}

fn header_value(value: &str) -> Result<HeaderValue, anyhow::Error> {
    HeaderValue::from_str(value).context("value is not a valid HTTP header")
}

/// Reads an RSA private key from PEM whatever its label and line wrapping.
/// The app's key is PKCS#8 under an "RSA PRIVATE KEY" (PKCS#1) label, and
/// wrapped at 68 columns with one shorter line; strict parsers refuse both.
fn parse_private_key_pem(pem: &str) -> Result<RsaPrivateKey> {
    let body: String = pem
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("-----"))
        .collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(body)
        .context("key body is not base64")?;
    RsaPrivateKey::from_pkcs1_der(&der)
        .or_else(|_| RsaPrivateKey::from_pkcs8_der(&der))
        .context("key is neither PKCS#1 nor PKCS#8 DER")
}

fn decode_hex(text: &str) -> Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        bail!("odd length");
    }
    (0..text.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&text[index..index + 2], 16)
                .with_context(|| format!("bad hex at {index}"))
        })
        .collect()
}

fn unix_seconds() -> i64 {
    unix_millis() / 1_000
}

fn unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::{pkcs1::EncodeRsaPrivateKey, pkcs8::EncodePublicKey};

    fn device(nickname: &str, open_status: Value) -> Value {
        json!({
            "deviceType": "LOCK",
            "wifiSN": format!("SN-{nickname}"),
            "lockNickname": nickname,
            "productModel": "TEST-1",
            "openStatus": open_status,
            "openStatusTime": 1_796_838_701,
            "power": 30,
            "online": "1",
            "rssi": "-33dBm",
            "autoLock": "0",
            "isRemoteUnlock": 0,
            "masterSn": "",
        })
    }

    #[test]
    fn parses_a_wifi_lock() {
        let lock = select_lock(&[device("Front door", json!(1))], "").expect("lock");
        assert_eq!(lock.name, "Front door");
        assert_eq!(lock.model.as_deref(), Some("TEST-1"));
        assert_eq!(lock.locked, Some(true));
        assert_eq!(lock.state_changed_at, Some(1_796_838_701));
        assert_eq!(lock.battery_percent, Some(30));
        assert!(lock.online);
        assert_eq!(lock.rssi_dbm, Some(-33));
        assert!(!lock.auto_lock);
        assert!(!lock.gateway);
        assert_eq!(lock.esn, "SN-Front door");
    }

    #[test]
    fn unknown_open_status_is_not_reported_as_unlocked() {
        assert_eq!(
            select_lock(&[device("Door", json!(0))], "").and_then(|lock| lock.locked),
            Some(false)
        );
        assert_eq!(
            select_lock(&[device("Door", json!(7))], "").and_then(|lock| lock.locked),
            None
        );
        assert_eq!(
            select_lock(&[device("Door", json!("1"))], "").and_then(|lock| lock.locked),
            Some(true)
        );
    }

    #[test]
    fn picks_the_named_lock_and_skips_gateways() {
        let gateway = json!({"deviceType": "GATEWAY", "wifiSN": "GW", "lockNickname": "Hub"});
        let devices = [
            gateway,
            device("Back door", json!(1)),
            device("Front door", json!(0)),
        ];
        assert_eq!(
            select_lock(&devices, "front DOOR").map(|lock| lock.name),
            Some("Front door".to_string())
        );
        assert_eq!(
            select_lock(&devices, "").map(|lock| lock.name),
            Some("Back door".to_string())
        );
        assert!(select_lock(&devices, "Garage").is_none());
    }

    #[test]
    fn loose_numbers() {
        assert_eq!(loose_i64(&json!("-33dBm")), Some(-33));
        assert_eq!(loose_i64(&json!("1")), Some(1));
        assert_eq!(loose_i64(&json!(200)), Some(200));
        assert_eq!(loose_i64(&json!("abc")), None);
    }

    #[test]
    fn command_body_signs_sorted_json_and_round_trips_through_the_cipher() {
        let mut rng = rand::thread_rng();
        let sign_key = RsaPrivateKey::new(&mut rng, 1024).expect("sign key");
        let encrypt_private = RsaPrivateKey::new(&mut rng, 1024).expect("encrypt key");
        let encrypt_public = RsaPublicKey::from(&encrypt_private);
        let hex: String = encrypt_public
            .to_public_key_der()
            .expect("der")
            .as_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let config = PhilipsHomeAccessConfig {
            username: "user".to_string(),
            password: "pass".to_string(),
            sign_key_pem: sign_key
                .to_pkcs1_pem(rsa::pkcs1::LineEnding::LF)
                .expect("pem")
                .to_string(),
            encrypt_key_hex: hex,
            login_token: "token".to_string(),
            ..PhilipsHomeAccessConfig::default()
        };
        let client = PhilipsClient::new(&config).expect("client");

        let body = client
            .encrypted_command_body("ESN1", 1_796_838_701_000)
            .expect("body");
        let ciphertext = base64::engine::general_purpose::STANDARD
            .decode(body["encryptData"].as_str().expect("encryptData"))
            .expect("base64");
        let plaintext: Vec<u8> = ciphertext
            .chunks(encrypt_private.size())
            .flat_map(|chunk| {
                encrypt_private
                    .decrypt(Pkcs1v15Encrypt, chunk)
                    .expect("decrypt")
            })
            .collect();
        let payload: Map<String, Value> = serde_json::from_slice(&plaintext).expect("json");
        assert_eq!(payload["esn"], "ESN1");
        assert_eq!(payload["userNumberId"], 0);
        assert_eq!(payload["reqTime"], "1796838701000");

        let mut unsigned = payload.clone();
        let signature = base64::engine::general_purpose::STANDARD
            .decode(
                unsigned
                    .remove("sign")
                    .expect("sign")
                    .as_str()
                    .expect("str"),
            )
            .expect("signature");
        let canonical = br#"{"esn":"ESN1","reqTime":"1796838701000","userNumberId":0}"#;
        assert_eq!(serde_json::to_vec(&unsigned).expect("json"), canonical);
        RsaPublicKey::from(&sign_key)
            .verify(
                Pkcs1v15Sign::new::<Sha256>(),
                &Sha256::digest(canonical),
                &signature,
            )
            .expect("signature verifies");
    }

    #[test]
    fn reads_a_pem_key_with_irregular_line_wrapping() {
        let key = RsaPrivateKey::new(&mut rand::thread_rng(), 1024).expect("key");
        let pem = key
            .to_pkcs1_pem(rsa::pkcs1::LineEnding::LF)
            .expect("pem")
            .to_string();
        let body: String = pem
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let (first, rest) = body.split_at(67);
        let rewrapped = format!(
            "-----BEGIN RSA PRIVATE KEY-----\n{first}\n{}\n-----END RSA PRIVATE KEY-----\n",
            rest.as_bytes()
                .chunks(68)
                .map(|chunk| std::str::from_utf8(chunk).expect("utf8"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(parse_private_key_pem(&rewrapped).expect("parse"), key);
    }

    #[test]
    fn reads_a_pkcs8_key_under_a_pkcs1_label() {
        use rsa::pkcs8::EncodePrivateKey;
        let key = RsaPrivateKey::new(&mut rand::thread_rng(), 1024).expect("key");
        let pkcs8 = key
            .to_pkcs8_pem(rsa::pkcs8::LineEnding::LF)
            .expect("pem")
            .replace("PRIVATE KEY", "RSA PRIVATE KEY");
        assert_eq!(parse_private_key_pem(&pkcs8).expect("parse"), key);
    }

    #[test]
    fn needs_every_secret() {
        assert!(PhilipsClient::new(&PhilipsHomeAccessConfig::default()).is_err());
    }
}
