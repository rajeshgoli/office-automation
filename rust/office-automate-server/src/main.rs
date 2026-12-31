#[tokio::main]
async fn main() -> anyhow::Result<()> {
    install_tls_provider()?;
    office_automate_server::run_cli().await
}

fn install_tls_provider() -> anyhow::Result<()> {
    // Install before any HTTP, WebSocket or MQTT client selects a provider.
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .map_err(|_| anyhow::anyhow!("TLS provider already installed"))
}

#[cfg(test)]
mod tests {
    use rustls::{NamedGroup, server::Acceptor};
    use tokio::{
        io::AsyncReadExt,
        net::TcpListener,
        time::{Duration, timeout},
    };

    #[tokio::test]
    async fn http_client_prefers_hybrid_and_offers_classical_groups() {
        super::install_tls_provider().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/", listener.local_addr().unwrap());
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let request = tokio::spawn(client.get(url).send());

        // Parse only the ClientHello. No certificate or external endpoint required.
        let hello = timeout(Duration::from_secs(5), async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut acceptor = Acceptor::default();
            let mut buf = [0; 4096];
            loop {
                let n = stream.read(&mut buf).await.unwrap();
                assert_ne!(n, 0);
                acceptor.read_tls(&mut &buf[..n]).unwrap();
                if let Some(accepted) = acceptor.accept().unwrap() {
                    break accepted;
                }
            }
        })
        .await
        .unwrap();
        request.abort();
        let client_hello = hello.client_hello();
        let groups = client_hello.named_groups().unwrap();
        assert_eq!(groups.first(), Some(&NamedGroup::X25519MLKEM768));
        assert!(groups.contains(&NamedGroup::X25519));
        assert!(groups.contains(&NamedGroup::secp256r1));
    }
}
