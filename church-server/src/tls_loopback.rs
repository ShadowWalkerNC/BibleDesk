use super::{denied, Error, R};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, HeaderName, Method, StatusCode, Uri, Version},
    middleware::Next,
    response::{IntoResponse, Response},
    Router,
};
use axum_server::tls_rustls::RustlsConfig;
use rustls::{pki_types::PrivateKeyDer, ServerConfig};
use rustls_pemfile::Item;
use std::{fs::File, io::Read, net::TcpListener, path::Path, sync::Arc};
use zeroize::Zeroizing;

const MAX_PEM_BYTES: u64 = 1024 * 1024;
fn tls_error() -> Error {
    Error(StatusCode::BAD_REQUEST, "TLS configuration is unavailable.")
}
fn bounded_pem(path: &Path) -> R<Zeroizing<Vec<u8>>> {
    let file = File::open(path).map_err(|_| tls_error())?;
    let metadata = file.metadata().map_err(|_| tls_error())?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_PEM_BYTES {
        return Err(tls_error());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(MAX_PEM_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| tls_error())?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_PEM_BYTES {
        return Err(tls_error());
    }
    Ok(bytes)
}
fn parse_config(cert: &[u8], key: &[u8]) -> R<RustlsConfig> {
    let mut certs = Vec::new();
    for item in rustls_pemfile::read_all(&mut &cert[..]) {
        match item.map_err(|_| tls_error())? {
            Item::X509Certificate(cert) => certs.push(cert),
            _ => return Err(tls_error()),
        }
    }
    if certs.is_empty() {
        return Err(tls_error());
    }
    let mut parsed: Option<PrivateKeyDer<'static>> = None;
    for item in rustls_pemfile::read_all(&mut &key[..]) {
        if parsed.is_some() {
            return Err(tls_error());
        }
        parsed = Some(match item.map_err(|_| tls_error())? {
            Item::Pkcs1Key(key) => key.into(),
            Item::Pkcs8Key(key) => key.into(),
            Item::Sec1Key(key) => key.into(),
            _ => return Err(tls_error()),
        });
    }
    let mut config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
            .map_err(|_| tls_error())?
            .with_no_client_auth()
            .with_single_cert(certs, parsed.ok_or_else(tls_error)?)
            .map_err(|_| tls_error())?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    config.max_early_data_size = 0;
    Ok(RustlsConfig::from_config(Arc::new(config)))
}
pub(super) fn config(cert: &Path, key: &Path) -> R<RustlsConfig> {
    parse_config(&bounded_pem(cert)?, &bounded_pem(key)?)
}
fn exact(h: &HeaderMap, name: HeaderName, value: &str, required: bool) -> bool {
    let values = h.get_all(name);
    let mut entries = values.iter();
    match entries.next() {
        None => !required,
        Some(first) => first.to_str().ok() == Some(value) && entries.next().is_none(),
    }
}
fn check_request(
    h: &HeaderMap,
    method: &Method,
    uri: &Uri,
    version: Version,
    origin: &str,
) -> R<()> {
    let host = origin.strip_prefix("https://").ok_or_else(denied)?;
    if version != Version::HTTP_11
        || uri.scheme().is_some()
        || uri.authority().is_some()
        || !exact(h, header::HOST, host, true)
        || !exact(
            h,
            header::ORIGIN,
            origin,
            !matches!(*method, Method::GET | Method::HEAD),
        )
        || h.keys().any(|key| {
            key.as_str() == "forwarded"
                || key.as_str().starts_with("x-forwarded-")
                || key.as_str() == "x-real-ip"
        })
    {
        return Err(denied());
    }
    let authorization = h.get_all(header::AUTHORIZATION);
    let mut entries = authorization.iter();
    if let Some(first) = entries.next() {
        if first.to_str().is_err() || entries.next().is_some() {
            return Err(denied());
        }
    }
    Ok(())
}
pub(super) async fn guard(State(origin): State<String>, req: Request, next: Next) -> Response {
    if let Err(error) = check_request(
        req.headers(),
        req.method(),
        req.uri(),
        req.version(),
        &origin,
    ) {
        return error.into_response();
    }
    next.run(req).await
}
pub(super) async fn serve(port: u16, config: RustlsConfig, router: Router) -> R<()> {
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|_| tls_error())?;
    // Tokio from_std requires nonblocking mode; a blocking accept can stall HTTPS requests.
    listener.set_nonblocking(true).map_err(|_| tls_error())?;
    // Existing axum-server listener integration and bounded TLS handshake timeout; no plaintext listener.
    let mut server = axum_server::from_tcp_rustls(listener, config)
        .map_err(|_| tls_error())?
        .http1_only();
    server
        .http_builder()
        .http1()
        .timer(hyper_util::rt::TokioTimer::new())
        .header_read_timeout(std::time::Duration::from_secs(10))
        .max_headers(64)
        .max_buf_size(32 * 1024);
    println!("Local church TLS review: https://127.0.0.1:{port}");
    server
        .serve(router.into_make_service())
        .await
        .map_err(|_| tls_error())
}

#[cfg(test)]
mod tests {
    use super::*;
    const ORIGIN: &str = "https://127.0.0.1:8443";
    fn headers() -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "127.0.0.1:8443".parse().unwrap());
        h.insert(header::ORIGIN, ORIGIN.parse().unwrap());
        h
    }
    fn valid(h: &HeaderMap, method: Method) -> bool {
        check_request(
            h,
            &method,
            &"/api".parse().unwrap(),
            Version::HTTP_11,
            ORIGIN,
        )
        .is_ok()
    }
    #[test]
    fn canonical_headers_and_origin_required_before_body() {
        assert!(valid(&headers(), Method::POST));
        let mut h = headers();
        h.remove(header::ORIGIN);
        assert!(valid(&h, Method::GET));
        assert!(!valid(&h, Method::POST));
        for origin in [
            "http://127.0.0.1:8443",
            "https://localhost:8443",
            "https://127.0.0.1",
            "null",
        ] {
            h.insert(header::ORIGIN, origin.parse().unwrap());
            assert!(!valid(&h, Method::POST));
            assert!(!valid(&h, Method::GET));
        }
        for host in [
            "localhost:8443",
            "127.0.0.1",
            "127.0.0.1:8444",
            "127.0.0.1:8443,127.0.0.1:8443",
        ] {
            let mut h = headers();
            h.insert(header::HOST, host.parse().unwrap());
            assert!(!valid(&h, Method::POST));
        }
        let mut h = headers();
        h.remove(header::HOST);
        assert!(!valid(&h, Method::GET));
    }
    #[test]
    fn duplicates_forwarding_and_non_origin_form_denied() {
        for (name, value) in [(header::HOST, "127.0.0.1:8443"), (header::ORIGIN, ORIGIN)] {
            let mut h = headers();
            h.append(name, value.parse().unwrap());
            assert!(!valid(&h, Method::POST));
        }
        for name in [
            "forwarded",
            "x-forwarded-for",
            "x-forwarded-proto",
            "x-forwarded-host",
            "x-forwarded-anything",
            "x-real-ip",
        ] {
            let mut h = headers();
            h.insert(HeaderName::from_static(name), "127.0.0.1".parse().unwrap());
            assert!(!valid(&h, Method::GET));
        }
        let mut h = headers();
        h.append(header::AUTHORIZATION, "Bearer one".parse().unwrap());
        h.append(header::AUTHORIZATION, "Bearer two".parse().unwrap());
        assert!(!valid(&h, Method::POST));
        assert!(check_request(
            &headers(),
            &Method::GET,
            &"https://127.0.0.1:8443/".parse().unwrap(),
            Version::HTTP_11,
            ORIGIN
        )
        .is_err());
        assert!(check_request(
            &headers(),
            &Method::GET,
            &"/".parse().unwrap(),
            Version::HTTP_10,
            ORIGIN
        )
        .is_err());
    }
    #[test]
    fn missing_and_malformed_pem_neutral_error() {
        for (cert, key) in [
            (b"".as_slice(), b"".as_slice()),
            (b"not a certificate".as_slice(), b"not a key".as_slice()),
            (
                b"-----BEGIN CERTIFICATE-----\n!!!\n-----END CERTIFICATE-----".as_slice(),
                b"bad".as_slice(),
            ),
        ] {
            let error = parse_config(cert, key).err().expect("invalid PEM rejected");
            assert_eq!(error.1, "TLS configuration is unavailable.");
        }
    }
}
