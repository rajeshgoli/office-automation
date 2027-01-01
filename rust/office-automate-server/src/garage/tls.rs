//! TLS termination for a dedicated garage broker. The sensor broker has its
//! own router and must never receive a copy of these topics or commands.
//!
//! rumqttd 0.20's built-in rustls feature requires an older, separate TLS
//! stack. Use the same provider as the rest of the service and forward only
//! completed TLS sessions to a password-protected IPv4 loopback listener.
use std::{
    collections::HashMap,
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use rumqttc::{MqttOptions, Transport};
use rumqttd::{
    ConnectionSettings, LinkType, Router, RouterConfig, Server, ServerSettings, protocol::v4::V4,
};
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    client::{WebPkiServerVerifier, danger::ServerCertVerifier},
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject},
};
use tokio::{
    io::{copy, split},
    net::{TcpListener, TcpStream},
    task::JoinSet,
    time::timeout,
};
use tokio_rustls::TlsAcceptor;

use crate::config::GarageMqttTls;

const USERNAME: &str = "garage";
const MAX_CONNECTIONS: usize = 12;

pub(super) struct Listener {
    acceptor: TlsAcceptor,
    listen: SocketAddr,
    password: String,
    options: MqttOptions,
}

impl Listener {
    pub(super) fn load(tls: &GarageMqttTls, sensor_port: u16) -> Result<Self> {
        ensure!(
            tls.listen.port() != 0 && tls.listen.port() != sensor_port,
            "garage TLS needs a dedicated nonzero port"
        );
        let password = fs::read_to_string(&tls.password_file)
            .context("cannot read garage MQTT password file")?;
        let password = password.trim_end_matches(['\r', '\n']).to_owned();
        ensure!(
            (16..=128).contains(&password.len()) && password.bytes().all(|b| b.is_ascii_graphic()),
            "garage MQTT password must be 16-128 printable non-space ASCII characters"
        );
        let cert = CertificateDer::from_pem_file(&tls.server_cert)
            .context("cannot load garage MQTT certificate")?;
        let key = PrivateKeyDer::from_pem_file(&tls.server_key)
            .context("cannot load garage MQTT private key")?;
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut roots = RootCertStore::empty();
        roots
            .add(cert.clone())
            .context("invalid garage MQTT certificate")?;
        let host = match tls.listen.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
            ip => ip,
        };
        // Catch expired or misaddressed identities while staging. Use the
        // same verifier for each real connection after cutover.
        let verifier =
            WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
                .build()?;
        verifier
            .verify_server_cert(&cert, &[], &ServerName::from(host), &[], UnixTime::now())
            .context("garage MQTT certificate is not valid for the local listener")?;
        let mut server = ServerConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .context("invalid garage MQTT server identity")?;
        // ESPHome's ESP8266 AsyncMqttClient 2.3.0 reserves 4421 bytes for
        // input, including BearSSL's 325 bytes of record overhead.
        server.max_fragment_size = Some(4096);
        let client = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_webpki_verifier(verifier)
            .with_no_client_auth();
        let mut options = MqttOptions::new(super::CLIENT_ID, (host.to_string(), tls.listen.port()));
        options.set_transport(Transport::tls_with_config(client.into()));
        options.set_credentials(USERNAME, password.clone());
        Ok(Self {
            listen: tls.listen,
            password,
            acceptor: TlsAcceptor::from(Arc::new(server)),
            options,
        })
    }

    pub(super) fn options(&self) -> MqttOptions {
        self.options.clone()
    }

    pub(super) async fn serve(self, prefix: &str) -> Result<()> {
        let listener = TcpListener::bind(self.listen)
            .await
            .context("cannot bind garage TLS port")?;
        // rumqttd takes an address, not a pre-bound socket. Poll its bind
        // first and stop all forwarding if the address was taken or the
        // broker exits. Never forward to an independently running broker.
        let local = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?;
        let mut server = broker(local, self.password, prefix);
        let serving = server.start(LinkType::Remote);
        tokio::pin!(serving);
        let mut sessions = JoinSet::new();
        loop {
            tokio::select! {
                biased;
                result = &mut serving => {
                    result.context("garage MQTT broker stopped")?;
                    bail!("garage MQTT broker stopped");
                }
                Some(_) = sessions.join_next() => {}
                incoming = listener.accept(), if sessions.len() < MAX_CONNECTIONS => {
                    let (socket, _) = incoming.context("garage TLS accept failed")?;
                    let acceptor = self.acceptor.clone();
                    sessions.spawn(async move {
                        if let Err(error) = forward(acceptor, socket, local).await {
                            tracing::debug!("garage TLS session ended: {error:#}");
                        }
                    });
                }
            }
        }
    }
}

async fn forward(acceptor: TlsAcceptor, socket: TcpStream, local: SocketAddr) -> Result<()> {
    let session = timeout(Duration::from_secs(10), acceptor.accept(socket)).await??;
    let mut broker = TcpStream::connect(local).await?;
    // An MQTT session ends as soon as either side hangs up. In particular,
    // a rejected login must free its slot even if the peer stays connected.
    let (mut reader, mut writer) = split(session);
    let (mut input, mut output) = broker.split();
    tokio::select! {
        result = copy(&mut reader, &mut output) => result?,
        result = copy(&mut input, &mut writer) => result?,
    };
    Ok(())
}

fn broker(listen: SocketAddr, password: String, prefix: &str) -> Server<V4> {
    let router = Router::new(
        1,
        RouterConfig {
            max_connections: MAX_CONNECTIONS,
            max_outgoing_packet_count: 200,
            max_segment_size: 1024 * 1024,
            max_segment_count: 10,
            initialized_filters: Some(vec![format!("{prefix}/#")]),
            ..Default::default()
        },
    );
    Server::new(
        ServerSettings {
            name: "garage-loopback".into(),
            listen,
            tls: None,
            next_connection_delay_ms: 1,
            connections: ConnectionSettings {
                connection_timeout_ms: 10_000,
                max_payload_size: 20 * 1024,
                max_inflight_count: 8,
                auth: Some(HashMap::from([(USERNAME.into(), password)])),
                external_auth: None,
                dynamic_filters: false,
            },
        },
        router.spawn(),
        V4,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::AppConfig,
        garage::{self, Garage, GarageAction},
    };
    use rumqttc::{AsyncClient, ConnectAuth, Event, EventLoop, Incoming, LastWill, QoS};
    use tempfile::TempDir;
    use tokio::time::sleep;

    const PREFIX: &str = "test/garage";
    const STATE: &str = "test/garage/cover/door/state";
    const COMMAND: &str = "test/garage/cover/door/command";
    const WAIT: Duration = Duration::from_secs(5);

    fn address() -> SocketAddr {
        std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
    }

    fn fixture() -> (TempDir, GarageMqttTls) {
        let dir = tempfile::tempdir().unwrap();
        let cfg = GarageMqttTls {
            listen: address(),
            server_cert: dir.path().join("test.crt"),
            server_key: dir.path().join("test.key"),
            password_file: dir.path().join("test.pw"),
            stage_only: false,
        };
        let test = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
        fs::write(&cfg.server_cert, test.cert.pem()).unwrap();
        fs::write(&cfg.server_key, test.signing_key.serialize_pem()).unwrap();
        fs::write(&cfg.password_file, "test-only-password\n").unwrap();
        (dir, cfg)
    }

    fn config(dir: &TempDir) -> AppConfig {
        let path = dir.path().join("mock.yaml");
        fs::write(
            &path,
            "home:\n  enabled: true\n  garage:\n    topic_prefix: test/garage\n",
        )
        .unwrap();
        let mut cfg = AppConfig::load_with_env(&path, |_| None).unwrap();
        cfg.runtime.mqtt_host = "127.0.0.1".to_owned();
        cfg.runtime.mqtt_port = address().port();
        cfg
    }

    fn start(garage: Arc<Garage>, config: &AppConfig) -> tokio::task::JoinHandle<()> {
        garage::start_configured(
            garage,
            &config.runtime.mqtt_host,
            config.runtime.mqtt_port,
            None,
            config.home.garage.mqtt_tls.as_ref(),
        )
    }

    fn board(tls: &GarageMqttTls) -> MqttOptions {
        let mut options = Listener::load(tls, 0).unwrap().options();
        options.set_client_id("test-board".into());
        options.set_last_will(LastWill::new(
            "test/garage/status",
            "offline",
            QoS::AtLeastOnce,
            true,
        ));
        options
    }

    async fn next(rx: &mut EventLoop) -> Incoming {
        timeout(WAIT, async {
            loop {
                if let Event::Incoming(item) = rx.poll().await.unwrap() {
                    return item;
                }
            }
        })
        .await
        .expect("missing MQTT packet")
    }

    async fn peer(options: MqttOptions) -> (AsyncClient, EventLoop) {
        let (client, mut rx) = AsyncClient::builder(options).capacity(10).build();
        assert!(matches!(next(&mut rx).await, Incoming::ConnAck(_)));
        client.subscribe(COMMAND, QoS::AtLeastOnce).await.unwrap();
        assert!(matches!(next(&mut rx).await, Incoming::SubAck(_)));
        (client, rx)
    }

    async fn publish((client, rx): &mut (AsyncClient, EventLoop), state: &str) {
        client
            .publish(STATE, QoS::AtLeastOnce, true, state.to_owned())
            .await
            .unwrap();
        assert!(matches!(next(rx).await, Incoming::PubAck(_)));
    }

    async fn until(condition: impl Fn() -> bool) {
        timeout(WAIT, async {
            while !condition() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    #[test]
    fn optional_tls_defaults_to_active_and_checks_inputs() {
        let (_dir, mut tls) = fixture();
        let example = r#"
listen: "127.0.0.1:8883"
server_cert: sample.crt
server_key: sample.key
password_file: sample.pw
"#;
        let config: GarageMqttTls = serde_yaml::from_str(example).unwrap();
        assert!(!config.stage_only);
        let typo = format!("{example}stage_onyl: true");
        assert!(serde_yaml::from_str::<GarageMqttTls>(&typo).is_err());
        assert!(Listener::load(&tls, tls.listen.port()).is_err());
        let original = tls.listen;
        tls.listen.set_ip("192.0.2.1".parse().unwrap());
        assert!(Listener::load(&tls, 0).is_err());
        tls.listen = original;
        let (_other, different) = fixture();
        tls.server_key = different.server_key;
        assert!(Listener::load(&tls, 0).is_err());
        fs::write(&tls.password_file, "\n").unwrap();
        assert!(
            Listener::load(&tls, 0)
                .err()
                .unwrap()
                .to_string()
                .contains("password")
        );
    }

    #[tokio::test]
    async fn serves_both_esp8266_tls12_and_hybrid_tls13() {
        use rustls::{NamedGroup, ProtocolVersion};
        let (_dir, tls) = fixture();
        let listener = Listener::load(&tls, 0).unwrap();
        let Transport::Tls(rumqttc::TlsConfiguration::Rustls(client)) =
            listener.options().transport()
        else {
            panic!("expected TLS")
        };
        let task = tokio::spawn(listener.serve(PREFIX));
        tokio::task::yield_now().await;
        let name = ServerName::from(tls.listen.ip());
        let socket = TcpStream::connect(tls.listen).await.unwrap();
        let tls13 = timeout(
            WAIT,
            tokio_rustls::TlsConnector::from(client).connect(name, socket),
        )
        .await
        .unwrap()
        .unwrap();
        let session = tls13.get_ref().1;
        assert_eq!(session.protocol_version(), Some(ProtocolVersion::TLSv1_3));
        assert_eq!(
            session.negotiated_key_exchange_group().unwrap().name(),
            NamedGroup::X25519MLKEM768
        );

        // Exercise MQTT itself with one of the board's supported TLS 1.2
        // suites and a small ECDSA server certificate.
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from_pem_file(&tls.server_cert).unwrap())
            .unwrap();
        let mut provider = rustls::crypto::aws_lc_rs::default_provider();
        provider.cipher_suites.retain(|suite| {
            suite.suite() == rustls::CipherSuite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256
        });
        let tls12 = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let mut options = board(&tls);
        options.set_transport(Transport::tls_with_config(tls12.into()));
        let _connected = peer(options).await;
        task.abort();
    }

    #[tokio::test]
    async fn rejects_plaintext_missing_or_bad_login_and_wrong_server_certificate() {
        let (_dir, tls) = fixture();
        let listener = Listener::load(&tls, 0).unwrap();
        let task = tokio::spawn(listener.serve(PREFIX));
        tokio::task::yield_now().await;
        // One unfinished handshake must not block the others.
        let _slow = TcpStream::connect(tls.listen).await.unwrap();
        let mut plain = board(&tls);
        plain.set_transport(Transport::tcp());
        let mut missing = board(&tls);
        missing.set_auth(ConnectAuth::None);
        let mut wrong = board(&tls);
        wrong.set_credentials(USERNAME, "not-the-password");
        let mut other_user = board(&tls);
        other_user.set_credentials("other", "test-only-password");
        let (_other, mut different) = fixture();
        different.listen = tls.listen;
        for opts in [plain, missing, wrong, other_user, board(&different)] {
            let (_tx, mut rx) = AsyncClient::builder(opts).capacity(5).build();
            timeout(WAIT, async {
                loop {
                    match rx.poll().await {
                        Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                            panic!("unexpected successful login")
                        }
                        Err(_) => break,
                        _ => {}
                    }
                }
            })
            .await
            .unwrap();
        }
        let _connected = peer(board(&tls)).await;
        task.abort();
    }

    #[tokio::test]
    async fn tls_setup_or_bind_failure_leaves_garage_offline() {
        let (dir, mut tls) = fixture();
        let mut cfg = config(&dir);
        let sensor = TcpListener::bind((Ipv4Addr::LOCALHOST, cfg.runtime.mqtt_port))
            .await
            .unwrap();
        let _conflict = TcpListener::bind(tls.listen).await.unwrap();
        let garage = Arc::new(Garage::new("Test", PREFIX));
        for i in 0..2 {
            if i == 1 {
                tls.server_key = dir.path().join("missing");
            }
            cfg.home.garage.mqtt_tls = Some(tls.clone());
            timeout(WAIT, start(garage.clone(), &cfg))
                .await
                .unwrap()
                .unwrap();
            assert!(garage.command(GarageAction::Stop).await.is_err());
        }
        assert!(
            timeout(Duration::from_millis(100), sensor.accept())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn failed_staging_and_absent_tls_preserve_the_legacy_connection() {
        let (dir, mut tls) = fixture();
        let mut cfg = config(&dir);
        let sensor = TcpListener::bind((Ipv4Addr::LOCALHOST, cfg.runtime.mqtt_port))
            .await
            .unwrap();
        tls.stage_only = true;
        tls.server_key = dir.path().join("missing");
        for setting in [None, Some(tls)] {
            cfg.home.garage.mqtt_tls = setting;
            let task = start(Arc::new(Garage::new("Test", PREFIX)), &cfg);
            let (_connection, _) = timeout(WAIT, sensor.accept()).await.unwrap().unwrap();
            task.abort();
            let _ = task.await;
        }
    }

    async fn isolated_workflow(stage_only: bool) {
        let (dir, mut tls) = fixture();
        let mut cfg = config(&dir);
        assert!(cfg.home.garage.mqtt_tls.is_none());
        let legacy = garage::legacy_options(&cfg.runtime.mqtt_host, cfg.runtime.mqtt_port, None);
        assert!(matches!(legacy.transport(), Transport::Tcp));
        let sensor_cfg = crate::mqtt::build_broker_config(
            "127.0.0.1",
            cfg.runtime.mqtt_port,
            &cfg.qingping,
            &[],
        )
        .unwrap();
        let mut sensor = Server::new(
            sensor_cfg.v4.unwrap().remove("qingping").unwrap(),
            Router::new(0, sensor_cfg.router).spawn(),
            V4,
        );
        let old = tokio::spawn(async move { sensor.start(LinkType::Remote).await.unwrap() });
        tls.stage_only = stage_only;
        cfg.home.garage.mqtt_tls = Some(tls.clone());
        let garage = Arc::new(Garage::new("Test", PREFIX));
        let task = start(garage.clone(), &cfg);
        tokio::task::yield_now().await;
        let mut plain = legacy;
        plain.set_client_id("legacy-test-board".to_owned());
        let mut old_board = peer(plain).await;
        let mut new_board = peer(board(&tls)).await;
        let (active, inactive) = if stage_only {
            (&mut old_board, &mut new_board)
        } else {
            (&mut new_board, &mut old_board)
        };
        until(|| garage.client.lock().unwrap().is_some()).await;
        publish(active, "closed").await;
        until(|| garage.door().state.as_deref() == Some("closed")).await;
        publish(inactive, "open").await;
        garage.command(GarageAction::Stop).await.unwrap();
        let Incoming::Publish(command) = next(&mut active.1).await else {
            panic!("expected command")
        };
        assert_eq!(command.topic.as_ref(), COMMAND.as_bytes());
        assert_eq!(command.payload.as_ref(), b"STOP");
        assert!(!command.retain);
        assert_eq!(command.qos, QoS::AtLeastOnce);
        assert!(
            timeout(Duration::from_millis(200), next(&mut inactive.1))
                .await
                .is_err()
        );
        assert_eq!(garage.door().state.as_deref(), Some("closed"));
        if !stage_only {
            drop(new_board);
            until(|| !garage.door().online).await;
            assert!(garage.command(GarageAction::Open).await.is_err());
            let (_tx, mut rx) = peer(board(&tls)).await;
            assert!(
                timeout(Duration::from_millis(200), next(&mut rx))
                    .await
                    .is_err()
            );
        }
        task.abort();
        old.abort();
    }

    #[tokio::test]
    async fn staging_keeps_legacy_control_only() {
        isolated_workflow(true).await;
    }

    #[tokio::test]
    async fn active_uses_only_tls_and_honors_last_will_and_dropped_commands() {
        isolated_workflow(false).await;
    }
}
