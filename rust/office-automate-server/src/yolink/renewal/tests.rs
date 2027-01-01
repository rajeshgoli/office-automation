use super::*;
use crate::config::YoLinkMqttTls;
use axum::{Json, Router, http::HeaderMap, routing::post};
use rumqttc::{ConnectAuth, Transport};
use serde_json::Value;
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

struct Fixture {
    dir: TempDir,
    tls: YoLinkMqttTls,
}

impl Fixture {
    // All identities are disposable, self-signed test data, never enrolled with a vendor.
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let tls = YoLinkMqttTls {
            auto_renew: true,
            client_key: dir.path().join("test.key"),
            client_cert: dir.path().join("test.pem"),
        };
        openssl(
            Command::new("openssl")
                .args([
                    "ecparam",
                    "-genkey",
                    "-name",
                    "prime256v1",
                    "-noout",
                    "-out",
                ])
                .arg(&tls.client_key),
        )
        .await
        .unwrap();
        // LibreSSL otherwise defaults to an X.509 v1 leaf, which rustls rejects.
        fs::write(
            dir.path().join("test.cnf"),
            "[req]\ndistinguished_name=dn\nx509_extensions=client\n[dn]\nCN=test\n[client]\nbasicConstraints=CA:FALSE\nextendedKeyUsage=clientAuth\n",
        ).unwrap();
        let fixture = Self { dir, tls };
        fs::write(&fixture.tls.client_cert, fixture.pem("1").await).unwrap();
        fixture
    }

    async fn pem(&self, days: &str) -> String {
        openssl(
            Command::new("openssl")
                .args([
                    "req", "-new", "-x509", "-subj", "/CN=test", "-days", days, "-key",
                ])
                .arg(&self.tls.client_key)
                .arg("-config")
                .arg(self.dir.path().join("test.cnf")),
        )
        .await
        .unwrap()
    }

    async fn cloud(&self, response: Value) -> YoLinkCloudClient {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let dir = self.dir.path().to_owned();
        let app = Router::new()
            .route(
                "/open/yolink/token",
                post(|| async { Json(json!({"access_token":"test-token"})) }),
            )
            .route(
                "/open/yolink/v2/api",
                post(
                    move |headers: HeaderMap, Json(body): Json<Value>| async move {
                        assert_eq!(headers["authorization"], "Bearer test-token");
                        assert_eq!(body["method"], "Home.requestUacCertificate");
                        assert_eq!(body["params"]["expire"], 180 * 86400);
                        let csr = body["params"]["csr"].as_str().unwrap();
                        assert!(csr.starts_with("-----BEGIN CERTIFICATE REQUEST-----"));
                        assert!(!csr.contains("PRIVATE KEY"));
                        fs::write(dir.join("request.csr"), csr).unwrap();
                        Json(response)
                    },
                ),
            );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        YoLinkCloudClient {
            config: YoLinkConfig {
                mqtt_port: 8883,
                mqtt_tls: Some(self.tls.clone()),
                http_url: format!("http://{address}"),
                ..Default::default()
            },
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
        }
    }

    fn read(&self) -> (Vec<u8>, Vec<u8>) {
        (
            fs::read(&self.tls.client_cert).unwrap(),
            fs::read(&self.tls.client_key).unwrap(),
        )
    }
}

fn issued(pem: &str) -> Value {
    json!({"code": "000000", "data":{"cert":{"pem":pem}}})
}

#[tokio::test]
async fn manual_and_plaintext_configs_do_not_start_renewal() {
    let manual: YoLinkConfig = serde_yaml::from_str(
        "mqtt_port: 8883\nmqtt_tls: {client_cert: manual.pem, client_key: manual.key}",
    )
    .unwrap();
    for config in [manual, YoLinkConfig::default()] {
        time::timeout(Duration::from_secs(1), run(&config))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn renewal_window_reuses_key_and_installs_only_after_probe() {
    let fixture = Fixture::new().await;
    let original = fixture.read();
    let renewed = fixture.pem("180").await;
    let cloud = fixture.cloud(issued(&renewed)).await;
    let (_, expiry) = dates(&fixture.tls.client_cert).await.unwrap();
    let not_yet = expiry - WINDOW - TimeDelta::seconds(1);
    assert!(
        renew_if_due(&cloud, not_yet, probe)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!fixture.dir.path().join("request.csr").exists());
    let result = renew_if_due(&cloud, expiry - WINDOW, |options| {
        assert_eq!(fixture.read(), original);
        assert!(matches!(options.transport(), Transport::Tls(_)));
        assert!(options.clean_session());
        assert_ne!(
            options.client_id(),
            mqtt_options(&cloud.config).unwrap().client_id()
        );
        assert!(matches!(
            options.auth(),
            ConnectAuth::UsernamePassword { username, .. } if username == "test-token"
        ));
        std::future::ready(Ok(()))
    })
    .await
    .unwrap();
    assert!(result.unwrap() > expiry);
    assert_eq!(fixture.read(), (renewed.into_bytes(), original.1));
    let public = openssl(
        Command::new("openssl")
            .args(["x509", "-noout", "-pubkey", "-in"])
            .arg(&fixture.tls.client_cert),
    )
    .await
    .unwrap();
    let csr_public = openssl(
        Command::new("openssl")
            .args(["req", "-verify", "-noout", "-pubkey", "-in"])
            .arg(fixture.dir.path().join("request.csr")),
    )
    .await
    .unwrap();
    // Some openssl versions print the verification status on stdout.
    assert!(csr_public.contains(public.trim()));
    assert!(
        renew_if_due(&cloud, Utc::now(), probe)
            .await
            .unwrap()
            .is_none()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&fixture.tls.client_cert)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

#[tokio::test]
async fn refuses_http_issuance_and_missing_keys_without_replacing_anything() {
    let fixture = Fixture::new().await;
    let original = fixture.read();
    let mut cloud = fixture.cloud(issued(&fixture.pem("180").await)).await;
    // The production client must reject this loopback HTTP service before sending a CSR.
    let error = check(&cloud.config).await.unwrap_err();
    assert_eq!(error.to_string(), "authenticating for renewal");
    cloud.config.mqtt_tls.as_mut().unwrap().client_key = fixture.dir.path().join("absent");
    let error = renew_if_due(&cloud, Utc::now(), probe).await.unwrap_err();
    assert_eq!(error.to_string(), "checking existing MQTT identity");
    assert!(!fixture.dir.path().join("request.csr").exists());
    assert!(!fixture.dir.path().join("absent").exists());
    assert_eq!(fixture.read(), original);
}

#[tokio::test]
async fn busy_certificate_defers_issuance_until_released() {
    let fixture = Fixture::new().await;
    let cloud = fixture.cloud(issued(&fixture.pem("180").await)).await;
    let guard = lock_certificate(&fixture.tls.client_cert).await.unwrap();
    let error = renew_if_due(&cloud, Utc::now(), probe).await.unwrap_err();
    assert_eq!(error.to_string(), "locking certificate for renewal");
    assert!(!fixture.dir.path().join("request.csr").exists());
    let release = async {
        time::sleep(Duration::from_millis(20)).await;
        drop(guard);
    };
    let (result, ()) = tokio::join!(lock_certificate(&fixture.tls.client_cert), release);
    assert!(result.is_ok());
}

#[tokio::test]
async fn cancellation_drops_staged_pem_and_releases_lock() {
    let fixture = Fixture::new().await;
    let original = fixture.read();
    let cloud = fixture.cloud(issued(&fixture.pem("180").await)).await;
    let initial_files = fs::read_dir(fixture.dir.path()).unwrap().count();
    let (ready, waiting) = tokio::sync::oneshot::channel();
    {
        let renewal = renew_if_due(&cloud, Utc::now(), |_| async move {
            ready.send(()).unwrap();
            std::future::pending().await
        });
        tokio::select! {
            _ = waiting => (),
            result = renewal => panic!("expected a pending probe, got {result:?}"),
        }
    }
    assert_eq!(fixture.read(), original);
    // The only additional file is the CSR captured by the test API.
    assert_eq!(
        fs::read_dir(fixture.dir.path()).unwrap().count(),
        initial_files + 1
    );
    lock_certificate(&fixture.tls.client_cert).await.unwrap();
}

#[tokio::test]
async fn rejects_bad_replacements_before_probe_and_preserves_identity() {
    let fixture = Fixture::new().await;
    let original = fixture.read();
    let wrong_key = Fixture::new().await;
    for response in [
        json!({"code":"rejected", "msg":"never-log-this"}),
        json!({"code":"000000", "data":{}}),
        issued("malformed"),
        issued(&fixture.pem("5").await),
        issued(&wrong_key.pem("180").await),
    ] {
        let cloud = fixture.cloud(response).await;
        let error = renew_if_due(&cloud, Utc::now(), |_| async {
            panic!("invalid replacement reached the broker")
        })
        .await
        .unwrap_err();
        assert!(!format!("{error:#}").contains("never-log-this"));
        assert_eq!(fixture.read(), original);
    }
}

#[tokio::test]
async fn failed_probe_and_concurrent_replacement_do_not_clobber_files() {
    let fixture = Fixture::new().await;
    let original = fixture.read();
    let cloud = fixture.cloud(issued(&fixture.pem("180").await)).await;
    let expired = Utc::now() + TimeDelta::days(2);
    let error = renew_if_due(&cloud, expired, |_| async { anyhow::bail!("rejected") })
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "testing replacement with MQTT broker");
    assert_eq!(fixture.read(), original);
    let other = fixture.pem("90").await;
    let error = renew_if_due(&cloud, expired, |_| async {
        fs::write(&fixture.tls.client_cert, &other)?;
        Ok(())
    })
    .await
    .unwrap_err();
    assert_eq!(error.to_string(), "certificate changed during renewal");
    assert_eq!(fixture.read(), (other.into_bytes(), original.1));
}

#[tokio::test]
async fn probe_requires_successful_mqtt_connack() {
    for code in [0u8, 5] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            assert_eq!(stream.read_u8().await.unwrap(), 0x10);
            let length = stream.read_u8().await.unwrap();
            let mut connect = vec![0; usize::from(length)];
            stream.read_exact(&mut connect).await.unwrap();
            stream.write_all(&[0x20, 2, 0, code]).await.unwrap();
            assert_eq!(stream.read(&mut [0; 1]).await.unwrap(), 0);
        });
        let options = MqttOptions::new("probe", ("127.0.0.1", port));
        assert_eq!(probe(options).await.is_ok(), code == 0);
        server.await.unwrap();
    }
}
