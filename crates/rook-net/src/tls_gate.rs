//! Owned loopback-only certificate fixtures. Their private key is public test
//! data, is never trusted by production roots, and is not included in releases.
use super::*;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
};

fn server_config(
    certificate: &[u8],
    version: &'static rustls::SupportedProtocolVersion,
) -> rustls::ServerConfig {
    let key = include_bytes!("../data/tls-fixture/server.pk8");
    rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(&[version])
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(certificate.to_vec())],
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.to_vec())),
    )
    .unwrap()
}

fn local_broker(url: &str, trusted: bool) -> Broker {
    let mut policy = Policy::default();
    policy.allow_loopback_origin(url).unwrap();
    let mut broker = Broker::new(policy).unwrap();
    if trusted {
        let ca = include_bytes!("../data/tls-fixture/ca.der");
        let mut roots = rustls::RootCertStore::empty();
        roots.add(CertificateDer::from(ca.to_vec())).unwrap();
        broker.tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    }
    broker
}

fn accept(listener: &TcpListener) -> std::io::Result<TcpStream> {
    let timeout = Duration::from_secs(3);
    let deadline = Instant::now() + timeout;
    let socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(error) => return Err(error),
        }
    };
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(timeout))?;
    socket.set_write_timeout(Some(timeout))?;
    Ok(socket)
}

#[test]
fn missing_or_unknown_tls_configuration_fails_closed_even_with_dangerous_options() {
    for builder in [
        reqwest::Client::builder(),
        reqwest::Client::builder().tls_backend_rustls(),
        reqwest::Client::builder().tls_danger_accept_invalid_certs(true),
        reqwest::Client::builder().tls_danger_accept_invalid_hostnames(true),
        reqwest::Client::builder().tls_backend_preconfigured(()),
    ] {
        assert!(
            builder.build().is_err(),
            "a TLS configuration must be supplied explicitly"
        );
    }
}

#[test]
fn preconfigured_tls_enforces_trust_hostname_and_expiry_before_http() {
    for (name, certificate, trusted, version, expected) in [
        (
            "valid-TLS13",
            include_bytes!("../data/tls-fixture/valid.der").as_slice(),
            true,
            &rustls::version::TLS13,
            true,
        ),
        (
            "valid-TLS12",
            include_bytes!("../data/tls-fixture/valid.der").as_slice(),
            true,
            &rustls::version::TLS12,
            true,
        ),
        (
            "untrusted-root",
            include_bytes!("../data/tls-fixture/valid.der").as_slice(),
            false,
            &rustls::version::TLS13,
            false,
        ),
        (
            "wrong-IP-name",
            include_bytes!("../data/tls-fixture/wrong-name.der").as_slice(),
            true,
            &rustls::version::TLS13,
            false,
        ),
        (
            "expired",
            include_bytes!("../data/tls-fixture/expired.der").as_slice(),
            true,
            &rustls::version::TLS13,
            false,
        ),
    ] {
        let config = server_config(certificate, version);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = std::thread::spawn(move || {
            let Ok(socket) = accept(&listener) else {
                return false;
            };
            let conn = rustls::ServerConnection::new(Arc::new(config)).unwrap();
            let mut stream = rustls::StreamOwned::new(conn, socket);
            let mut bytes = [0; 4096];
            match stream.read(&mut bytes) {
                Ok(size) if bytes[..size].starts_with(b"GET ") => {
                    let body = b"<p>TLS accepted</p>";
                    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html;charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
                    stream.write_all(body).unwrap();
                    stream.flush().unwrap();
                    true
                }
                result => {
                    eprintln!("owned TLS server {name}: {result:?}");
                    false
                }
            }
        });
        let url = format!("https://{address}/");
        let broker = local_broker(&url, trusted);
        let response = broker.fetch(&url);
        let received_http = server.join().unwrap();
        assert_eq!(
            response.is_ok(),
            expected,
            "{name}: {:?}",
            response.as_ref().err()
        );
        if let Ok(document) = response {
            assert!(document.html.contains("TLS accepted"), "{name}");
        }
        assert_eq!(
            received_http, expected,
            "{name}: HTTP must follow authenticated TLS"
        );
    }
}

#[test]
fn authenticated_redirect_reuses_a_connection_only_within_the_fetch() {
    let config = Arc::new(server_config(
        include_bytes!("../data/tls-fixture/valid.der"),
        &rustls::version::TLS13,
    ));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("https://{}", listener.local_addr().unwrap());
    let broker = local_broker(&base, true);

    let server = std::thread::spawn(move || {
        let connect = || {
            let socket = accept(&listener).unwrap();
            let conn = rustls::ServerConnection::new(config.clone()).unwrap();
            BufReader::new(rustls::StreamOwned::new(conn, socket))
        };
        let assert_get = |stream: &mut BufReader<_>, path| {
            let mut line = String::new();
            stream.read_line(&mut line).unwrap();
            assert_eq!(line, format!("GET {path} HTTP/1.1\r\n"));
            loop {
                line.clear();
                assert!(stream.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
            }
        };
        let mut first = connect();
        assert_get(&mut first, "/start");
        first
            .get_mut()
            .write_all(b"HTTP/1.1 302 Found\r\nLocation: /finish\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
        assert_get(&mut first, "/finish");
        first
            .get_mut()
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK")
            .unwrap();

        let mut second = connect();
        assert_get(&mut second, "/other");
        second
            .get_mut()
            .write_all(
                b"HTTP/1.1 302 Found\r\nLocation: /after-body\r\nContent-Length: 4\r\n\r\nskip",
            )
            .unwrap();

        let mut third = connect();
        assert_get(&mut third, "/after-body");
        third
            .get_mut()
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK")
            .unwrap();
    });
    let first = broker.fetch(&format!("{base}/start")).unwrap();
    let second = broker.fetch(&format!("{base}/other")).unwrap();
    assert_eq!(
        (first.url, first.html),
        (format!("{base}/finish"), "OK".into())
    );
    assert_eq!(
        (second.url, second.html),
        (format!("{base}/after-body"), "OK".into())
    );
    server.join().unwrap();
}

#[test]
fn top_level_navigation_can_finish_a_delayed_tls_handshake() {
    let certificate = include_bytes!("../data/tls-fixture/valid.der");
    for navigation in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("https://{}/", listener.local_addr().unwrap());
        let config = server_config(certificate, &rustls::version::TLS13);
        let server = std::thread::spawn(move || -> std::io::Result<()> {
            let socket = accept(&listener)?;
            std::thread::sleep(Duration::from_millis(3300));
            let conn = rustls::ServerConnection::new(Arc::new(config)).unwrap();
            let mut stream = rustls::StreamOwned::new(conn, socket);
            let mut request = String::new();
            BufReader::new(&mut stream).read_line(&mut request)?;
            if !request.starts_with("GET ") {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "expected GET"));
            }
            let body = b"<p>ok</p>";
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )?;
            stream.write_all(body)?;
            stream.flush()
        });
        let broker = local_broker(&url, true);
        let result = if navigation {
            broker.fetch(&url).map(|page| page.status)
        } else {
            broker
                .fetch_raw(&url, 128, NAV_TIMEOUT, None, None, None)
                .map(|page| page.status)
        };
        let served = server.join().unwrap();
        if navigation {
            assert_eq!(result.unwrap(), 200);
            served.unwrap();
        } else {
            assert!(result.is_err());
            assert!(served.is_err());
        }
    }
}
