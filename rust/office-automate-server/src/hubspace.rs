//! HubSpace (Afero) cloud client for smart plugs.
//!
//! HubSpace publishes no API. This follows what the HubSpace Android app
//! sends, as reimplemented by the MIT-licensed aioafero library:
//! - log in through the account's Keycloak realm with PKCE: fetch the login
//!   form, post the email and password, swap the code for tokens. The bearer
//!   is the `id_token`, which lasts about two minutes and is refreshed with
//!   the refresh token.
//! - list the account's metadevices with their state
//! - switch a plug by writing its `power` function

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use rand::RngCore;
use reqwest::{StatusCode, Url, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;

use crate::config::HubspaceConfig;

const AUTH_BASE: &str = "https://accounts.hubspaceconnect.com/auth/realms/thd";
const CLIENT_ID: &str = "hubspace_android";
const REDIRECT_URI: &str = "hubspace-app://loginredirect";
const API_BASE: &str = "https://api2.afero.net";
const DATA_HOST: &str = "semantics2.afero.net";
const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 15; office-automate Build/test; wv) \
    AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/138.0.7204.63 Mobile Safari/537.36";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Refresh the bearer this long before it expires.
const TOKEN_MARGIN: Duration = Duration::from_secs(10);
/// Device classes that are a single on/off load.
const PLUG_CLASSES: &[&str] = &["power-outlet", "switch", "landscape-transformer"];

/// A plug as the cloud last reported it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plug {
    /// Metadevice id with everything but letters and digits removed, safe in
    /// a URL path.
    pub id: String,
    pub name: String,
    pub on: Option<bool>,
    pub available: bool,
    #[serde(skip)]
    pub control: PlugControl,
}

/// Which cloud switches a plug, and what is written there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlugControl {
    Hubspace {
        /// The metadevice id commands go to.
        metadevice_id: String,
        /// The function written to switch it: `power` or `toggle`, and its
        /// instance.
        function_class: String,
        function_instance: Option<String>,
    },
    SmartLife {
        device_id: String,
        /// The status code that is its on/off.
        code: String,
    },
}

/// One line per device on the account, for the smoke test.
#[derive(Debug, Clone)]
pub struct DeviceSummary {
    pub name: String,
    pub device_class: String,
    pub power: Option<String>,
}

struct Session {
    bearer: String,
    refresh_token: String,
    expires_at: Instant,
    account_id: String,
}

pub struct HubspaceClient {
    http: reqwest::Client,
    config: HubspaceConfig,
    session: AsyncMutex<Option<Session>>,
}

impl HubspaceClient {
    pub fn new(config: &HubspaceConfig) -> Result<Self> {
        if !config.is_configured() {
            bail!("hubspace needs email and password");
        }
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(USER_AGENT)
            .build()
            .context("failed to build HubSpace HTTP client")?;
        Ok(Self {
            http,
            config: config.clone(),
            session: AsyncMutex::new(None),
        })
    }

    /// Every device on the account, raw.
    pub async fn devices(&self) -> Result<Vec<Value>> {
        let (bearer, account_id) = self.bearer().await?;
        let url = format!(
            "{API_BASE}/v1/accounts/{account_id}/metadevices?expansions=state,capabilities,semantics"
        );
        let response = self
            .http
            .get(url)
            .header(header::HOST, DATA_HOST)
            .bearer_auth(bearer)
            .send()
            .await
            .context("HubSpace device list request failed")?;
        let status = response.status();
        if !status.is_success() {
            self.forget_session_on_auth_error(status).await;
            bail!("HubSpace device list returned {status}");
        }
        let devices: Value = response
            .json()
            .await
            .context("HubSpace device list returned non-JSON")?;
        match devices {
            Value::Array(devices) => Ok(devices),
            _ => bail!("HubSpace device list is not a list"),
        }
    }

    /// The plugs to show: the configured ones in config order, or every plug
    /// on the account when none are configured.
    pub async fn plugs(&self) -> Result<Vec<Plug>> {
        let devices = self.devices().await?;
        Ok(select_plugs(&devices, &self.config))
    }

    /// Turns a plug on or off.
    pub async fn set_power(
        &self,
        metadevice_id: &str,
        function_class: &str,
        function_instance: Option<&str>,
        on: bool,
    ) -> Result<()> {
        let (bearer, account_id) = self.bearer().await?;
        let url = format!("{API_BASE}/v1/accounts/{account_id}/metadevices/{metadevice_id}/state");
        let body = json!({
            "metadeviceId": metadevice_id,
            "values": [{
                "functionClass": function_class,
                "functionInstance": function_instance,
                "value": if on { "on" } else { "off" },
                "lastUpdateTime": unix_millis(),
            }],
        });
        let response = self
            .http
            .put(url)
            .header(header::HOST, DATA_HOST)
            .bearer_auth(bearer)
            .json(&body)
            .send()
            .await
            .context("HubSpace state request failed")?;
        let status = response.status();
        if !status.is_success() {
            self.forget_session_on_auth_error(status).await;
            bail!("HubSpace refused the plug command: {status}");
        }
        Ok(())
    }

    async fn forget_session_on_auth_error(&self, status: StatusCode) {
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            *self.session.lock().await = None;
        }
    }

    /// A bearer good for at least a few more seconds, and the account id.
    async fn bearer(&self) -> Result<(String, String)> {
        let mut guard = self.session.lock().await;
        if let Some(session) = guard.as_ref()
            && session.expires_at > Instant::now() + TOKEN_MARGIN
        {
            return Ok((session.bearer.clone(), session.account_id.clone()));
        }
        let refreshed = match guard.as_ref() {
            Some(session) => match self.refresh(&session.refresh_token).await {
                Ok(tokens) => Some((tokens, session.account_id.clone())),
                Err(error) => {
                    tracing::info!("HubSpace token refresh failed ({error:#}); logging in again");
                    None
                }
            },
            None => None,
        };
        let session = match refreshed {
            Some((tokens, account_id)) => tokens.into_session(account_id),
            None => {
                let tokens = self.login().await?;
                let account_id = self.account_id(&tokens.id_token).await?;
                tokens.into_session(account_id)
            }
        };
        let result = (session.bearer.clone(), session.account_id.clone());
        *guard = Some(session);
        Ok(result)
    }

    async fn login(&self) -> Result<Tokens> {
        let verifier = pkce_verifier();
        let challenge = pkce_challenge(&verifier);
        let mut auth_url = Url::parse(&format!("{AUTH_BASE}/protocol/openid-connect/auth"))?;
        auth_url
            .query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", CLIENT_ID)
            .append_pair("redirect_uri", REDIRECT_URI)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("scope", "openid offline_access");
        let page = self
            .http
            .get(auth_url)
            .send()
            .await
            .context("HubSpace login page request failed")?;
        let code = if page.status().is_redirection() {
            code_from_location(&page)?
        } else {
            if !page.status().is_success() {
                bail!("HubSpace login page returned {}", page.status());
            }
            let cookies = cookie_header(page.headers());
            let html = page
                .text()
                .await
                .context("HubSpace login page unreadable")?;
            let action = form_action(&html, "kc-form-login")
                .ok_or_else(|| anyhow!("HubSpace login page has no login form"))?;
            let response = self
                .http
                .post(action)
                .header(header::COOKIE, cookies)
                .header("x-requested-with", "io.afero.partner.hubspace")
                .form(&[
                    ("username", self.config.email.trim()),
                    ("password", self.config.password.as_str()),
                    ("credentialId", ""),
                ])
                .send()
                .await
                .context("HubSpace login request failed")?;
            if response.status().is_redirection() {
                code_from_location(&response)?
            } else {
                let body = response.text().await.unwrap_or_default();
                if body.contains("kc-otp-login-form") {
                    bail!(
                        "HubSpace wants an emailed one-time code for this login, which OA does \
                         not handle"
                    );
                }
                bail!("HubSpace login failed: check hubspace.email and hubspace.password");
            }
        };
        let response = self
            .http
            .post(format!("{AUTH_BASE}/protocol/openid-connect/token"))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", REDIRECT_URI),
                ("code_verifier", verifier.as_str()),
                ("client_id", CLIENT_ID),
            ])
            .send()
            .await
            .context("HubSpace token request failed")?;
        read_tokens(response).await
    }

    async fn refresh(&self, refresh_token: &str) -> Result<Tokens> {
        let response = self
            .http
            .post(format!("{AUTH_BASE}/protocol/openid-connect/token"))
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
                ("scope", "openid email offline_access profile"),
                ("client_id", CLIENT_ID),
            ])
            .send()
            .await
            .context("HubSpace token refresh request failed")?;
        read_tokens(response).await
    }

    async fn account_id(&self, bearer: &str) -> Result<String> {
        let response = self
            .http
            .get(format!("{API_BASE}/v1/users/me"))
            .bearer_auth(bearer)
            .send()
            .await
            .context("HubSpace account request failed")?;
        if !response.status().is_success() {
            bail!("HubSpace account request returned {}", response.status());
        }
        let me: Value = response
            .json()
            .await
            .context("HubSpace account returned non-JSON")?;
        me.pointer("/accountAccess/0/account/accountId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| anyhow!("HubSpace account response has no account id"))
    }
}

#[derive(Deserialize)]
struct Tokens {
    id_token: String,
    refresh_token: String,
    expires_in: Option<u64>,
}

impl Tokens {
    fn into_session(self, account_id: String) -> Session {
        Session {
            bearer: self.id_token,
            refresh_token: self.refresh_token,
            expires_at: Instant::now() + Duration::from_secs(self.expires_in.unwrap_or(118)),
            account_id,
        }
    }
}

async fn read_tokens(response: reqwest::Response) -> Result<Tokens> {
    let status = response.status();
    if !status.is_success() {
        let body: Value = response.json().await.unwrap_or(Value::Null);
        let reason = body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("no reason given");
        bail!("HubSpace token endpoint returned {status}: {reason}");
    }
    response
        .json()
        .await
        .context("HubSpace token response is not the expected JSON")
}

/// The device list's plugs: configured ones by name, in config order, or all
/// of them.
pub fn select_plugs(devices: &[Value], config: &HubspaceConfig) -> Vec<Plug> {
    let plugs: Vec<Plug> = devices.iter().filter_map(plug_from_device).collect();
    if config.plugs.is_empty() {
        return plugs;
    }
    config
        .plugs
        .iter()
        .filter_map(|wanted| {
            let device = wanted.device.trim();
            plugs
                .iter()
                .find(|plug| plug.name.eq_ignore_ascii_case(device))
                .map(|plug| Plug {
                    name: if wanted.name.trim().is_empty() {
                        plug.name.clone()
                    } else {
                        wanted.name.trim().to_string()
                    },
                    ..plug.clone()
                })
        })
        .collect()
}

fn plug_from_device(device: &Value) -> Option<Plug> {
    if device.get("typeId").and_then(Value::as_str) != Some("metadevice.device") {
        return None;
    }
    let device_class = device
        .pointer("/description/device/deviceClass")
        .and_then(Value::as_str)?;
    if !PLUG_CLASSES.contains(&device_class) {
        return None;
    }
    let metadevice_id = device.get("id").and_then(Value::as_str)?.to_string();
    let values = device
        .pointer("/state/values")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    // A multi-outlet plug has a `toggle` per outlet and a `power` for the
    // whole plug; switch the whole plug when it has one.
    let function = |class: &str| {
        values
            .iter()
            .find(|value| value.get("functionClass").and_then(Value::as_str) == Some(class))
    };
    let power = function("power").or_else(|| function("toggle"));
    let available = values
        .iter()
        .find(|value| value.get("functionClass").and_then(Value::as_str) == Some("available"))
        .and_then(|value| value.get("value"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let on = power
        .and_then(|value| value.get("value"))
        .and_then(Value::as_str)
        .and_then(|value| match value {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        });
    Some(Plug {
        id: metadevice_id
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect(),
        name: device
            .get("friendlyName")
            .and_then(Value::as_str)
            .unwrap_or("Plug")
            .to_string(),
        on,
        available,
        control: PlugControl::Hubspace {
            function_class: power
                .and_then(|value| value.get("functionClass"))
                .and_then(Value::as_str)
                .unwrap_or("power")
                .to_string(),
            function_instance: power
                .and_then(|value| value.get("functionInstance"))
                .and_then(Value::as_str)
                .map(str::to_string),
            metadevice_id,
        },
    })
}

/// One line per device for the smoke test: name, class and power.
pub fn summarize_devices(devices: &[Value]) -> Vec<DeviceSummary> {
    devices
        .iter()
        .filter(|device| device.get("typeId").and_then(Value::as_str) == Some("metadevice.device"))
        .map(|device| DeviceSummary {
            name: device
                .get("friendlyName")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string(),
            device_class: device
                .pointer("/description/device/deviceClass")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string(),
            power: device
                .pointer("/state/values")
                .and_then(Value::as_array)
                .and_then(|values| {
                    values.iter().find(|value| {
                        matches!(
                            value.get("functionClass").and_then(Value::as_str),
                            Some("power" | "toggle")
                        )
                    })
                })
                .and_then(|value| value.get("value"))
                .map(|value| match value {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                }),
        })
        .collect()
}

fn pkce_verifier() -> String {
    let mut bytes = [0u8; 48];
    rand::thread_rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE
        .encode(bytes)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

fn pkce_challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// `name=value` of every cookie the response sets, joined for a Cookie
/// header.
fn cookie_header(headers: &header::HeaderMap) -> String {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .filter_map(|value| value.split(';').next())
        .map(str::trim)
        .filter(|pair| !pair.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}

/// The `action` URL of the form with this id, HTML entities decoded.
fn form_action(html: &str, form_id: &str) -> Option<String> {
    let marker = format!("id=\"{form_id}\"");
    let at = html.find(&marker)?;
    let start = html[..at].rfind("<form")?;
    let end = start + html[start..].find('>')?;
    let tag = &html[start..end];
    let action_at = tag.find("action=\"")? + "action=\"".len();
    let action_end = action_at + tag[action_at..].find('"')?;
    Some(tag[action_at..action_end].replace("&amp;", "&"))
}

fn code_from_location(response: &reqwest::Response) -> Result<String> {
    let location = response
        .headers()
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| anyhow!("HubSpace login redirect has no location"))?;
    let url = Url::parse(location).context("HubSpace login redirect is not a URL")?;
    url.query_pairs()
        .find(|(key, _)| key == "code")
        .map(|(_, value)| value.into_owned())
        .ok_or_else(|| anyhow!("HubSpace login redirect has no code"))
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HubspacePlugConfig;

    fn device(id: &str, name: &str, class: &str, power: &str) -> Value {
        json!({
            "id": id,
            "typeId": "metadevice.device",
            "friendlyName": name,
            "description": {"device": {"deviceClass": class}},
            "state": {"values": [
                {"functionClass": "power", "functionInstance": null, "value": power},
                {"functionClass": "available", "functionInstance": null, "value": true},
            ]},
        })
    }

    fn whole_plug(id: &str) -> PlugControl {
        PlugControl::Hubspace {
            metadevice_id: id.into(),
            function_class: "power".into(),
            function_instance: None,
        }
    }

    #[test]
    fn plugs_are_outlets_and_switches_with_their_power() {
        let devices = vec![
            device("a1-b2", "Lamp", "power-outlet", "on"),
            device("c3-d4", "Porch", "light", "off"),
            json!({"id": "x", "typeId": "metadevice.room", "friendlyName": "Room"}),
        ];
        let plugs = select_plugs(&devices, &HubspaceConfig::default());
        assert_eq!(plugs.len(), 1);
        assert_eq!(plugs[0].id, "a1b2");
        assert_eq!(plugs[0].name, "Lamp");
        assert_eq!(plugs[0].on, Some(true));
        assert!(plugs[0].available);
        assert_eq!(plugs[0].control, whole_plug("a1-b2"));
    }

    #[test]
    fn a_multi_outlet_plug_switches_as_a_whole() {
        let mut plug = device("m", "Twin", "power-outlet", "off");
        plug["state"]["values"] = json!([
            {"functionClass": "toggle", "functionInstance": "outlet-1", "value": "on"},
            {"functionClass": "power", "functionInstance": null, "value": "off"},
            {"functionClass": "toggle", "functionInstance": "outlet-2", "value": "on"},
        ]);
        let plugs = select_plugs(&[plug], &HubspaceConfig::default());
        assert_eq!(plugs[0].control, whole_plug("m"));
        assert_eq!(plugs[0].on, Some(false));
    }

    #[test]
    fn configured_plugs_are_renamed_and_ordered() {
        let devices = vec![
            device("1", "Plug A", "power-outlet", "off"),
            device("2", "Plug B", "switch", "on"),
        ];
        let config = HubspaceConfig {
            plugs: vec![
                HubspacePlugConfig {
                    name: "Second".into(),
                    device: "plug b".into(),
                },
                HubspacePlugConfig {
                    name: "Missing".into(),
                    device: "nope".into(),
                },
                HubspacePlugConfig {
                    name: String::new(),
                    device: "Plug A".into(),
                },
            ],
            ..HubspaceConfig::default()
        };
        let plugs = select_plugs(&devices, &config);
        let names: Vec<_> = plugs.iter().map(|plug| plug.name.as_str()).collect();
        assert_eq!(names, ["Second", "Plug A"]);
        assert_eq!(plugs[0].on, Some(true));
    }

    #[test]
    fn login_form_action_is_found_and_unescaped() {
        let html = r#"<div><form id="kc-form-login" onsubmit="x" action="https://h/auth?session_code=s&amp;execution=e&amp;tab_id=t" method="post"><input></form>"#;
        assert_eq!(
            form_action(html, "kc-form-login").as_deref(),
            Some("https://h/auth?session_code=s&execution=e&tab_id=t")
        );
        assert_eq!(form_action(html, "kc-otp-login-form"), None);
    }

    #[test]
    fn pkce_challenge_is_unpadded_sha256() {
        let verifier = pkce_verifier();
        assert!(verifier.chars().all(|c| c.is_ascii_alphanumeric()));
        // PKCE wants 43 to 128 characters.
        assert!(verifier.len() >= 43);
        let challenge = pkce_challenge(&verifier);
        assert_eq!(challenge.len(), 43);
        assert!(!challenge.contains(['=', '+', '/']));
        assert_eq!(challenge, pkce_challenge(&verifier));
    }

    #[test]
    fn cookies_keep_only_name_and_value() {
        let mut headers = header::HeaderMap::new();
        headers.append(
            header::SET_COOKIE,
            "AUTH_SESSION_ID=abc; Path=/; Secure".parse().unwrap(),
        );
        headers.append(
            header::SET_COOKIE,
            "KC_RESTART=xyz; HttpOnly".parse().unwrap(),
        );
        assert_eq!(
            cookie_header(&headers),
            "AUTH_SESSION_ID=abc; KC_RESTART=xyz"
        );
    }
}
