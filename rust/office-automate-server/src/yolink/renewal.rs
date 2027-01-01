//! YoLink UAC renewals must reuse the enrolled key. Never write the key, interrupt the
//! subscriber or fall back to plaintext. The subscriber reloads the PEM on reconnect.
use std::{
    fs::{self, File, TryLockError},
    io::Write,
    path::Path,
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, NaiveDateTime, TimeDelta, Utc};
use rumqttc::{Event, EventLoop, Incoming, MqttOptions};
use serde_json::json;
use tempfile::NamedTempFile;
use tokio::{process::Command, time};

use super::{YoLinkCloudClient, YoLinkConfig, mqtt_options};

const WINDOW: TimeDelta = TimeDelta::days(30);
const VALIDITY_SECONDS: u64 = 180 * 86_400;
const DAILY: Duration = Duration::from_secs(86_400);
const RETRY: Duration = Duration::from_secs(6 * 3600);

pub(super) async fn run(config: &YoLinkConfig) {
    if !config.mqtt_tls.as_ref().is_some_and(|tls| tls.auto_renew) {
        return;
    }

    loop {
        let delay = match time::timeout(Duration::from_secs(60), check(config)).await {
            Ok(Ok(())) => DAILY,
            Ok(Err(error)) => {
                // Avoid logging HTTP bodies, certificate material or underlying command output.
                tracing::warn!("YoLink certificate check failed ({error}); retrying in 6 hours");
                RETRY
            }
            Err(_) => {
                tracing::warn!("YoLink certificate check timed out; retrying in 6 hours");
                RETRY
            }
        };
        time::sleep(delay).await;
    }
}

async fn check(config: &YoLinkConfig) -> Result<()> {
    let cloud = YoLinkCloudClient {
        config: config.clone(),
        http: reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .context("creating renewal client")?,
    };
    let expiry = renew_if_due(&cloud, Utc::now(), probe).await?;
    if let Some(expiry) = expiry {
        tracing::info!(%expiry, "YoLink MQTT client certificate renewed and verified");
    } else {
        tracing::info!("YoLink MQTT certificate checked; renewal not due");
    }
    Ok(())
}

// A short-lived lock (e.g. another check finishing) need not defer renewal
// for six hours. Reopen on each attempt in case the file was replaced.
async fn lock_certificate(path: &Path) -> Result<File> {
    let mut retries = 5;
    loop {
        let file = File::open(path).context("opening certificate")?;
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if retries > 0 => {
                retries -= 1;
                time::sleep(Duration::from_millis(50)).await;
            }
            Err(error) => return Err(error).context("locking certificate for renewal"),
        }
    }
}

async fn renew_if_due<F, Fut>(
    cloud: &YoLinkCloudClient,
    checked_at: DateTime<Utc>,
    verify: F,
) -> Result<Option<DateTime<Utc>>>
where
    F: FnOnce(MqttOptions) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let config = &cloud.config;
    let tls = config.mqtt_tls.as_ref().context("MQTT TLS is required")?;
    let path = &tls.client_cert;
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "expected a regular certificate file"
    );
    let _lock = lock_certificate(path).await?;
    let original = fs::read(path)?;
    let (_, expires) = dates(path).await?;
    if expires > checked_at + WINDOW {
        return Ok(None);
    }

    // Check the installed identity and write access before asking the vendor to issue.
    ensure!(
        path != &tls.client_key && !String::from_utf8_lossy(&original).contains("PRIVATE KEY"),
        "certificate and private key must be in separate files"
    );
    mqtt_options(config).context("checking existing MQTT identity")?;
    let mut candidate = NamedTempFile::new_in(path.parent().context("certificate directory")?)
        .context("staging certificate")?;
    let csr = openssl(
        Command::new("openssl")
            .args([
                "req",
                "-new",
                "-sha256",
                "-passin",
                "pass:",
                "-subj",
                "/CN=MQTT Client",
                "-key",
            ])
            .arg(&tls.client_key),
    )
    .await
    .context("signing renewal request with the enrolled key")?;
    let token = cloud
        .authenticate()
        .await
        .context("authenticating for renewal")?;
    let response = cloud
        .api_call(
            &token,
            "Home.requestUacCertificate",
            Some(json!({ "expire": VALIDITY_SECONDS, "csr": csr })),
        )
        .await
        .context("requesting replacement certificate")?;
    let pem = response["data"]["cert"]["pem"]
        .as_str()
        .context("missing replacement PEM")?;
    candidate.write_all(pem.as_bytes())?;
    candidate.as_file().sync_all()?;

    let (start, end) = dates(candidate.path()).await?;
    // Issuance may have crossed a second boundary since the initial expiry check.
    let now = Utc::now();
    ensure!(
        start <= now && end > now + WINDOW && end > expires,
        "unusable replacement validity"
    );
    let mut trial = config.clone();
    trial.mqtt_tls = Some(crate::config::YoLinkMqttTls {
        client_cert: candidate.path().to_owned(),
        ..tls.clone()
    });
    let mut options = mqtt_options(&trial).context("checking replacement against enrolled key")?;
    // A second connection using the production client ID would evict the active listener.
    options.set_client_id(format!("oa-check-{:08x}", rand::random::<u32>()));
    options.set_clean_session(true);
    options.set_credentials(&token, "");
    verify(options)
        .await
        .context("testing replacement with MQTT broker")?;

    ensure!(
        fs::read(path)? == original,
        "certificate changed during renewal"
    );
    candidate
        .persist(path)
        .context("installing verified certificate")?;
    Ok(Some(end))
}

async fn probe(options: MqttOptions) -> Result<()> {
    // rumqttc returns an error on refused CONNACK. Drop the clean session immediately
    // after acceptance, without publishing or subscribing.
    let mut connection = EventLoop::new(options, 1);
    ensure!(
        matches!(
            connection.poll().await?,
            Event::Incoming(Incoming::ConnAck(_))
        ),
        "expected MQTT acknowledgement"
    );
    Ok(())
}

async fn openssl(command: &mut Command) -> Result<String> {
    let result = command
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .context("running openssl")?;
    ensure!(result.status.success(), "openssl command failed");
    Ok(String::from_utf8(result.stdout)?)
}

async fn dates(path: &Path) -> Result<(DateTime<Utc>, DateTime<Utc>)> {
    let output = openssl(
        Command::new("openssl")
            .args(["x509", "-noout", "-dates", "-in"])
            .arg(path),
    )
    .await
    .context("reading certificate dates")?;
    let parse = |prefix: &str| -> Result<_> {
        let value = output
            .lines()
            .find_map(|l| l.strip_prefix(prefix))
            .context("missing certificate date")?;
        Ok(NaiveDateTime::parse_from_str(value, "%b %e %T %Y GMT")?.and_utc())
    };
    Ok((parse("notBefore=")?, parse("notAfter=")?))
}

#[cfg(test)]
mod tests;
