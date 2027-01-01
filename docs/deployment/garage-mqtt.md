# Garage MQTT over TLS

With Home enabled and a garage topic prefix set, the default garage connection uses the existing Qingping broker. The optional `home.garage.mqtt_tls` block starts a separate MQTT v3.1.1 broker. Its TLS listener forwards to a password-protected loopback socket on the same machine. Neither broker forwards messages to the other. Any client with the garage password can send commands, so keep that password exclusive to the board and the server.

| Configuration | App reads state and sends commands through | TLS listener |
| --- | --- | --- |
| No `mqtt_tls` block | Existing broker | Off |
| `stage_only: true` | Existing broker | Isolated from the app |
| `stage_only: false` or omitted inside the block | Garage TLS broker only | Required |

If the active TLS listener or its credentials fail, the garage stays offline. Other integrations keep running. During staging, the existing path is still in use and has its original security properties.

## Prepare

Save the working server configuration, firmware image, board configuration and secrets privately. Confirm that a firmware recovery method is available. Keep the opener stationary and use passive state checks throughout the switch. The apps can temporarily lose the garage connection.

The firmware contains both network and MQTT credentials. Use USB or an already [encrypted OTA channel](https://esphome.io/guides/security_best_practices/#ota-encryption) when installing it. An OTA password alone does not encrypt firmware. The MQTT setting leaves the board's API, web server and update access unchanged.

Use one self-signed PEM server certificate, its matching private key, and a separate random password file readable only by the service account. Use 16–128 visible ASCII characters without spaces and a single optional trailing newline. Include the listen IP in the certificate's IP subject alternative names. For a wildcard bind, also include the loopback address used by the app (`127.0.0.1` or `::1`). Prefer an explicit local interface and restrict access to trusted clients.

## Stage and switch

1. Add the example block from [config.example.yaml](../../config.example.yaml) under the existing garage entry with `stage_only: true`. Choose a port distinct from Qingping. Use absolute file paths. Restart the signed server and verify the old garage feed and sensor ingestion still work.
2. Check the listener with a TLS client that trusts only the saved certificate. Verify the expected IP, a successful authenticated MQTT connection, and rejection of plaintext and missing or incorrect credentials. Use a unique client ID. Do not publish commands.
3. Prepare the board with its existing topic prefix and the new broker port, username `garage`, and password stored in ESPHome secrets. For ESP8266 with ESPHome 2026.12, set `mqtt.ssl_fingerprints` to a list containing the single SHA-1 fingerprint of the saved **server certificate**. Read it from the local file with `openssl x509 -in server.pem -noout -fingerprint -sha1`. The board uses [certificate pinning](https://esphome.io/components/mqtt/#tls-esp8266) and conventional TLS 1.2. The pin checks one certificate without validating a CA chain. SHA-1 pinning has limitations, and this board connection has no post-quantum protection. Replacing or renewing the certificate requires a matching firmware update. Keep the private key only on the server.
4. In the approved maintenance window, update the board. Confirm fresh availability and state on the TLS listener using a read-only subscription. Set `stage_only: false` and restart the server. Check for fresh state in the app, an authenticated board session, and continued sensor ingestion. The app connects to exactly one broker at a time. Closing still requires confirmation.

## Roll back

Before updating the board, removing the staged block and restarting restores the original setup. After updating the board, restore the saved firmware and matching server configuration as a pair. Use the board's documented recovery path if network updates are unavailable. Verify current garage state and sensor ingestion again. Restoring the original firmware also restores the original transport.

## Local verification

`cargo test --locked --lib garage::` uses disposable loopback brokers and synthetic identities. It exercises the two routes, TLS 1.2, hybrid TLS 1.3, rejected logins, incorrect certificates, offline handling and non-retained mock commands. No hardware is required.
