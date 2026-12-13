//! Fixtures shared by the crate's unit tests.

/// Deterministic bytes that start like a DOCX (ZIP local file header).
pub(crate) fn synthetic_docx(len: usize) -> Vec<u8> {
    let mut bytes = b"PK\x03\x04\x14\x00\x08\x08\x08\x00".to_vec();
    let mut state: u32 = 0x1234_5678;
    while bytes.len() < len {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        bytes.push((state >> 24) as u8);
    }
    bytes.truncate(len);
    bytes
}

/// Base64 wrapped at 76 columns with CRLF, as mailers send it.
pub(crate) fn base64_76(bytes: &[u8]) -> String {
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    encoded
        .as_bytes()
        .chunks(76)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// What the scripted server does when a command starts with a given text.
pub(crate) enum Reply {
    /// Answer with the command's tag and this text (`NO [NONEXISTENT] …`).
    Tagged(String),
    /// Drop the connection without an answer (and without TLS close_notify,
    /// as a lost network does). A clean close would not do: async-imap reads
    /// the end of a clean stream as an empty successful answer.
    Hangup,
}

/// A logged-in [`crate::ImapClient`] talking to a loopback TLS server that
/// answers each command from `script`: the first entry whose text starts the
/// command (after its tag) decides the reply; `LOGIN` is always accepted and
/// any other command gets `BAD`. Real servers are not needed to see the error
/// texts the client builds from their answers.
pub(crate) async fn scripted_client(script: Vec<(&'static str, Reply)>) -> crate::ImapClient {
    use std::sync::Arc;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    alcedo_tls::ensure_crypto_provider();
    let cert = rustls::pki_types::CertificateDer::from(
        include_bytes!("../tests/fixtures/test-server-cert.der").to_vec(),
    );
    // A throwaway key made with openssl for these tests only; it guards nothing.
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(
        include_bytes!("../tests/fixtures/test-server-key.der")
            .to_vec()
            .into(),
    );
    let server_config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert.clone()], key)
        .expect("server config");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("local addr").port();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_config));
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.expect("accept");
        let mut tls = BufReader::new(acceptor.accept(tcp).await.expect("tls accept"));
        tls.write_all(b"* OK scripted IMAP server ready\r\n")
            .await
            .expect("greeting");
        let mut line = String::new();
        while tls.read_line(&mut line).await.expect("read command") > 0 {
            let (tag, command) = line
                .trim_end()
                .split_once(' ')
                .unwrap_or((line.trim_end(), ""));
            let reply = if command.starts_with("LOGIN ") {
                Some("OK logged in".to_string())
            } else {
                match script.iter().find(|(start, _)| command.starts_with(start)) {
                    Some((_, Reply::Tagged(text))) => Some(text.clone()),
                    Some((_, Reply::Hangup)) => None,
                    None => Some("BAD not in the script".to_string()),
                }
            };
            let Some(reply) = reply else { return };
            let answer = format!("{tag} {reply}\r\n");
            tls.write_all(answer.as_bytes()).await.expect("answer");
            tls.flush().await.expect("flush");
            line.clear();
        }
    });

    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert).expect("trust the test certificate");
    let client_config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(client_config));
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect");
    let name = rustls::pki_types::ServerName::try_from("localhost").expect("server name");
    let tls = connector.connect(name, tcp).await.expect("tls connect");
    let mut client = async_imap::Client::new(tls);
    client
        .read_response()
        .await
        .expect("greeting")
        .expect("greeting line");
    let session = client
        .login("user", "test-password")
        .await
        .map_err(|(err, _)| err)
        .expect("login");
    crate::ImapClient::from_session(
        session,
        "user@example.com".to_string(),
        crate::ImapServerCaps::default(),
        None,
    )
}
