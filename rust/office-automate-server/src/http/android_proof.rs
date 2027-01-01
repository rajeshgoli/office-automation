//! Compatibility observations for Android clients already admitted by mTLS.
//! No result here grants or denies access. The enrollment fingerprint is
//! short, and the ML-DSA key is bound to this request only, not enrolled.
use std::{collections::HashMap, sync::Mutex, time::Duration};

use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_ASN1, ML_DSA_65, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey,
    VerificationAlgorithm,
};
use axum::{
    body::{Body, HttpBody},
    extract::Request,
    http::{HeaderMap, Method},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, stream};
use http_body_util::{BodyExt, BodyStream, StreamBody};
use sha2::{Digest, Sha256};

use crate::db;

const DEVICE: &str = "x-oa-device-proof";
const SIGNATURE: &str = "x-oa-ml-dsa-65";
const WINDOW: i64 = 120;
const MAX_BODY: u64 = 65_536;
const MAX_NONCES: usize = 4096;

#[derive(Default)]
pub(super) struct Observer {
    // Only verified requests enter this bounded, process-local replay cache.
    seen: Mutex<HashMap<[u8; 18], i64>>,
}

fn route(request: &Request) -> Option<(&'static str, &'static str)> {
    let path = request.uri().path();
    let app = match path {
        "/status"
        | "/ws"
        | "/hvac"
        | "/hvac/temperature-bands"
        | "/erv"
        | "/blinds"
        | "/presence" => "office",
        _ if path.starts_with("/history/") => "office",
        "/house" => "home",
        _ if path.starts_with("/house/") => "home",
        _ => return None,
    };
    let kind = match *request.method() {
        Method::GET if path == "/ws" => "socket",
        Method::GET => "read",
        Method::POST => "command",
        _ => return None,
    };
    Some((app, kind))
}

impl Observer {
    pub(super) async fn observe(&self, request: &mut Request, fingerprint: Option<&str>) {
        let Some((app, kind)) = route(request) else {
            return;
        };
        let now = chrono::Utc::now().timestamp();
        let result = self.check(request, app, fingerprint, now).await;
        // Log only fixed categories, never a URL, identity, key, header or body.
        tracing::info!(app, kind, result, "Android device proof observation");
    }

    async fn check(
        &self,
        request: &mut Request,
        app: &str,
        fingerprint: Option<&str>,
        now: i64,
    ) -> &'static str {
        let headers = request.headers();
        if !headers.contains_key(DEVICE) && !headers.contains_key(SIGNATURE) {
            return "missing";
        }
        let (Some(proof), Some(signature), Some(fingerprint)) = (
            single(headers, DEVICE),
            single(headers, SIGNATURE),
            fingerprint,
        ) else {
            return "invalid";
        };
        // The RSA variant carries a 294-byte public key and 256-byte signature.
        if proof.len() > 3500 || signature.len() != 4412 {
            return "invalid";
        }
        let proof = proof.to_owned();
        let signature = signature.to_owned();
        let Some(digest) = digest_body(request.body_mut()).await else {
            return "unobserved";
        };
        let target = request.uri().path_and_query().map_or("/", |p| p.as_str());
        let suffix = format!("{}\n{target}\n{digest}", request.method());
        let Some((nonce, timestamp)) = verify(&proof, &signature, app, fingerprint, now, &suffix)
        else {
            return "invalid";
        };
        let Ok(mut seen) = self.seen.lock() else {
            return "unobserved";
        };
        seen.retain(|_, expiry| *expiry >= now);
        if seen.contains_key(&nonce) {
            return "replay";
        }
        if seen.len() >= MAX_NONCES {
            return "unobserved";
        }
        seen.insert(nonce, timestamp + WINDOW);
        "verified"
    }
}

fn single<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let mut values = headers.get_all(key).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

fn verify(
    proof: &str,
    signature: &str,
    app: &str,
    fingerprint: &str,
    now: i64,
    suffix: &str,
) -> Option<([u8; 18], i64)> {
    let (metadata, device_signature) = proof.rsplit_once('.')?;
    let mut fields = metadata.split('.');
    let version = fields.next()?;
    if fields.next()? != app {
        return None;
    }
    let timestamp = fields.next()?.parse::<i64>().ok()?;
    if now.abs_diff(timestamp) > WINDOW as u64 {
        return None;
    }
    let nonce = STANDARD.decode(fields.next()?).ok()?.try_into().ok()?;
    let device = fields.next()?;
    let pq = fields.next()?;
    if fields.next().is_some() || pq.len() != 2632 {
        return None;
    }
    let device_key = STANDARD.decode(device).ok()?;
    let device_signature = STANDARD.decode(device_signature).ok()?;
    // The signed version selects exactly one algorithm. Only accept the
    // public key and signature sizes used by the two enrollment formats.
    let algorithm: &dyn VerificationAlgorithm = match version {
        "v1" if device_key.len() == 91 && device_signature.len() <= 72 => &ECDSA_P256_SHA256_ASN1,
        "v1-rsa" if device_key.len() == 294 && device_signature.len() == 256 => {
            &RSA_PKCS1_2048_8192_SHA256
        }
        _ => return None,
    };

    // The enrollment record hashes OpenSSL's trimmed, 64-column SPKI PEM.
    let mut pem = String::from("-----BEGIN PUBLIC KEY-----\n");
    for line in device.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(line).ok()?);
        pem.push('\n');
    }
    pem.push_str("-----END PUBLIC KEY-----");
    if db::fingerprint_public_key(&pem) != fingerprint {
        return None;
    }
    let text = format!("OA-ANDROID-REQUEST-V1\n{metadata}\n{suffix}");
    UnparsedPublicKey::new(algorithm, device_key)
        .verify(text.as_bytes(), &device_signature)
        .ok()?;
    let pq_key = STANDARD.decode(pq).ok()?;
    let pq_signature = STANDARD.decode(signature).ok()?;
    if pq_key.len() != 1974 || pq_signature.len() != 3309 {
        return None;
    }
    UnparsedPublicKey::new(&ML_DSA_65, pq_key)
        .verify(text.as_bytes(), &pq_signature)
        .ok()?;
    Some((nonce, timestamp))
}

// Some command handlers never extract the JSON body. Inspect a bounded
// prefix here and always give the handler back every frame, including errors,
// trailers and any unread tail. A slow or large body just skips observation.
async fn digest_body(body: &mut Body) -> Option<String> {
    if body.is_end_stream() {
        return Some(STANDARD.encode(Sha256::digest([])));
    }
    if body.size_hint().lower() > MAX_BODY {
        return None;
    }
    let mut frames = Vec::new();
    let mut digest = Sha256::new();
    let mut size = 0;
    let complete = tokio::time::timeout(Duration::from_secs(1), async {
        while let Some(frame) = body.frame().await {
            frames.push(frame);
            let bytes = frames.last()?.as_ref().ok()?.data_ref()?;
            size += bytes.len() as u64;
            if size > MAX_BODY || frames.len() > 128 {
                return None;
            }
            digest.update(bytes);
        }
        Some(())
    })
    .await;
    let prefix = stream::iter(frames);
    if matches!(complete, Ok(Some(()))) {
        *body = Body::new(StreamBody::new(prefix));
        Some(STANDARD.encode(digest.finalize()))
    } else {
        let remaining = BodyStream::new(std::mem::take(body));
        *body = Body::new(StreamBody::new(prefix.chain(remaining)));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Bytes, to_bytes},
        http::HeaderValue,
    };
    use std::io;

    // Produced by DeviceProofInterceptorTest using generated, disposable
    // keys. Only the two public HTTP headers are retained. The fingerprint
    // comes independently from OpenSSL's public key output at enrollment.
    const HEADERS: &str = include_str!("android_request_fixture.txt");
    const NOW: i64 = 1_798_775_371;
    const ENROLLED: Option<&str> = Some("594479ae79ebc51c");
    const TARGET: &str = "/house/light%20one?mode=a%2Bb";

    fn command(body: Body) -> Request {
        let mut headers = HEADERS.lines();
        Request::post(TARGET)
            .header(DEVICE, headers.next().unwrap())
            .header(SIGNATURE, headers.next().unwrap())
            .body(body)
            .unwrap()
    }

    #[tokio::test]
    async fn legacy_office_signatures_require_the_matching_key_format_and_registration() {
        // Same Android test source and independent OpenSSL fingerprint as the EC fixture.
        let mut lines = include_str!("android_rsa_request_fixture.txt").lines();
        let proof = lines.next().unwrap();
        let signature = lines.next().unwrap();
        let fingerprint = Some("186c4671ef6c59f2");
        let now = 1_798_779_553;
        let request = |proof: &str, signature: &str| {
            Request::post("/hvac")
                .header(DEVICE, proof)
                .header(SIGNATURE, signature)
                .body(Body::from("{}"))
                .unwrap()
        };
        let observer = Observer::default();
        let mut valid = request(proof, signature);
        assert_eq!(
            observer.check(&mut valid, "office", ENROLLED, now).await,
            "invalid"
        );
        let mut mislabeled = request(&proof.replacen("v1-rsa.", "v1.", 1), signature);
        assert_eq!(
            observer
                .check(&mut mislabeled, "office", fingerprint, now)
                .await,
            "invalid"
        );
        let mut wrong_body = request(proof, signature);
        *wrong_body.body_mut() = Body::from("{ }");
        assert_eq!(
            observer
                .check(&mut wrong_body, "office", fingerprint, now)
                .await,
            "invalid"
        );
        for key in [DEVICE, SIGNATURE] {
            let mut corrupted = request(proof, signature);
            let mut value = corrupted.headers()[key].as_bytes().to_vec();
            let i = value.len() - 7;
            value[i] = if value[i] == b'A' { b'B' } else { b'A' };
            corrupted
                .headers_mut()
                .insert(key, HeaderValue::from_bytes(&value).unwrap());
            assert_eq!(
                observer
                    .check(&mut corrupted, "office", fingerprint, now)
                    .await,
                "invalid"
            );
        }
        for result in ["verified", "replay"] {
            assert_eq!(
                observer.check(&mut valid, "office", fingerprint, now).await,
                result
            );
        }
        assert_eq!(to_bytes(valid.into_body(), 16).await.unwrap(), "{}");
    }

    #[tokio::test]
    async fn android_command_is_verified_once_and_original_body_survives() {
        let observer = Observer::default();
        let bytes = stream::iter([
            Ok::<_, io::Error>(Bytes::from_static(b"{")),
            Ok(Bytes::from_static(b"}")),
        ]);
        let mut request = command(Body::from_stream(bytes));
        assert_eq!(route(&request), Some(("home", "command")));
        for result in ["verified", "replay"] {
            assert_eq!(
                observer.check(&mut request, "home", ENROLLED, NOW).await,
                result
            );
        }
        assert_eq!(to_bytes(request.into_body(), 16).await.unwrap(), "{}");
    }

    #[tokio::test]
    async fn both_signatures_enrollment_timestamp_and_exact_target_are_required_for_a_match() {
        let observer = Observer::default();
        let mut request = command(Body::from("{}"));
        assert_eq!(
            observer.check(&mut request, "office", ENROLLED, NOW).await,
            "invalid"
        );
        assert_eq!(
            observer
                .check(&mut request, "home", Some("other"), NOW)
                .await,
            "invalid"
        );
        assert_eq!(
            observer.check(&mut request, "home", None, NOW).await,
            "invalid"
        );
        for now in [NOW - WINDOW - 1, NOW + WINDOW + 1] {
            assert_eq!(
                observer.check(&mut request, "home", ENROLLED, now).await,
                "invalid"
            );
        }
        *request.uri_mut() = "/house/light%20one?mode=a+b".parse().unwrap();
        assert_eq!(
            observer.check(&mut request, "home", ENROLLED, NOW).await,
            "invalid"
        );
        *request.uri_mut() = TARGET.parse().unwrap();
        *request.method_mut() = Method::GET;
        assert_eq!(
            observer.check(&mut request, "home", ENROLLED, NOW).await,
            "invalid"
        );
        for key in [DEVICE, SIGNATURE] {
            let mut request = command(Body::from("{}"));
            let value = request.headers().get(key).unwrap().clone();
            request.headers_mut().append(key, value.clone());
            assert_eq!(
                observer.check(&mut request, "home", ENROLLED, NOW).await,
                "invalid"
            );
            let mut corrupted = value.as_bytes().to_vec();
            let i = corrupted.len() - 5;
            corrupted[i] = if corrupted[i] == b'A' { b'B' } else { b'A' };
            request
                .headers_mut()
                .insert(key, HeaderValue::from_bytes(&corrupted).unwrap());
            assert_eq!(
                observer.check(&mut request, "home", ENROLLED, NOW).await,
                "invalid"
            );
            request.headers_mut().remove(key);
            assert_eq!(
                observer.check(&mut request, "home", ENROLLED, NOW).await,
                "invalid"
            );
        }
        let mut changed = command(Body::from("{ }"));
        assert_eq!(
            observer.check(&mut changed, "home", ENROLLED, NOW).await,
            "invalid"
        );
        assert_eq!(to_bytes(changed.into_body(), 16).await.unwrap(), "{ }");
        let mut original = command(Body::from("{}"));
        assert_eq!(
            observer
                .check(&mut original, "home", ENROLLED, NOW + WINDOW)
                .await,
            "verified"
        );
    }

    #[tokio::test]
    async fn unsigned_and_unrelated_requests_pass_through() {
        let observer = Observer::default();
        let mut unsigned = Request::post("/hvac").body(Body::from("original")).unwrap();
        assert_eq!(route(&unsigned), Some(("office", "command")));
        assert_eq!(
            observer.check(&mut unsigned, "office", ENROLLED, NOW).await,
            "missing"
        );
        assert_eq!(
            to_bytes(unsigned.into_body(), 16).await.unwrap(),
            "original"
        );
        for (path, expected) in [
            ("/ws", Some(("office", "socket"))),
            ("/history/sessions?day=1", Some(("office", "read"))),
            ("/status", Some(("office", "read"))),
            ("/house", Some(("home", "read"))),
            ("/house/zones/1/history", Some(("home", "read"))),
            ("/auth/device/start", None),
            ("/apps/home/meta.json", None),
            ("/deploy/home", None),
            ("/housekeeping", None),
        ] {
            assert_eq!(
                route(&Request::get(path).body(Body::empty()).unwrap()),
                expected
            );
        }
    }

    #[tokio::test]
    async fn preserves_large_streams_and_errors_even_when_inspection_stops_early() {
        let observer = Observer::default();
        let parts = stream::iter([
            Ok::<_, io::Error>(Bytes::from(vec![7; MAX_BODY as usize])),
            Ok(Bytes::from_static(b"over")),
            Ok(Bytes::from_static(b"tail")),
        ]);
        let mut request = command(Body::from_stream(parts));
        assert_eq!(
            observer.check(&mut request, "home", ENROLLED, NOW).await,
            "unobserved"
        );
        let bytes = to_bytes(request.into_body(), 100_000).await.unwrap();
        assert_eq!(&bytes[MAX_BODY as usize..], b"overtail");
        let mut body = Body::from_stream(stream::iter([
            Ok(Bytes::from_static(b"prefix")),
            Err(io::Error::other("test error")),
        ]));
        assert!(digest_body(&mut body).await.is_none());
        let mut data = body.into_data_stream();
        assert_eq!(data.next().await.unwrap().unwrap(), "prefix");
        assert!(data.next().await.unwrap().is_err());
    }
}
