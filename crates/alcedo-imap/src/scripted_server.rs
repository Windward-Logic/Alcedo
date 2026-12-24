//! A loopback IMAP server that answers from a script, for tests in this crate
//! and (with the `test-support` feature) in `alcedo-sync`. Real servers are not
//! needed to see what the client and the engine do with a server's answer.

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::{ImapClient, ImapServerCaps};

/// What the scripted server does when a command starts with a given text.
#[derive(Clone)]
pub enum Reply {
    /// Answer with the command's tag and this text (`NO [NONEXISTENT] …`).
    Tagged(String),
    /// Send these untagged lines (`* SEARCH 4 7`, without the `* `), then
    /// the command's tag and `tagged`.
    Answer {
        untagged: Vec<String>,
        tagged: String,
    },
    /// Drop the connection without an answer (and without TLS close_notify,
    /// as a lost network does).
    Hangup,
    /// Close the connection cleanly (TLS close_notify) without an answer, as
    /// a server restart or an idle timeout does.
    Close,
    /// Send these untagged lines, then close cleanly before the tagged line:
    /// an answer cut off part way.
    CutOff(Vec<String>),
}

impl Reply {
    /// [`Reply::Answer`] from string slices.
    pub fn answer(untagged: &[&str], tagged: &str) -> Self {
        Self::Answer {
            untagged: untagged.iter().map(|line| (*line).to_string()).collect(),
            tagged: tagged.to_string(),
        }
    }

    /// [`Reply::CutOff`] from string slices.
    pub fn cut_off(untagged: &[&str]) -> Self {
        Self::CutOff(untagged.iter().map(|line| (*line).to_string()).collect())
    }
}

/// `* line` for each untagged line. A line may hold a literal (`{5}\r\nhello`).
fn untagged_lines(untagged: &[String]) -> String {
    untagged
        .iter()
        .map(|line| format!("* {line}\r\n"))
        .collect()
}

/// Every command the scripted server received, without its tag, in order.
/// Shared with the server task; the lock is held only to push or copy.
#[derive(Clone, Default)]
pub struct CommandLog(Arc<Mutex<Vec<String>>>);

impl CommandLog {
    pub fn commands(&self) -> Vec<String> {
        self.0.lock().expect("command log").clone()
    }

    /// True when any received command starts with `start` (`"UID STORE"`).
    pub fn has_command(&self, start: &str) -> bool {
        self.commands()
            .iter()
            .any(|command| command.starts_with(start))
    }

    fn push(&self, command: &str) {
        self.0
            .lock()
            .expect("command log")
            .push(command.to_string());
    }
}

/// A logged-in [`ImapClient`] (no capabilities) talking to a loopback TLS
/// server that answers each command from `script`: the first entry whose text
/// starts the command (after its tag) decides the reply; `LOGIN` is always
/// accepted and any other command gets `BAD`.
pub async fn scripted_client(script: Vec<(&'static str, Reply)>) -> ImapClient {
    scripted_client_with(ImapServerCaps::default(), script)
        .await
        .0
}

/// [`scripted_client`] with these capabilities, and the log of the commands
/// the server received.
pub async fn scripted_client_with(
    capabilities: ImapServerCaps,
    script: Vec<(&'static str, Reply)>,
) -> (ImapClient, CommandLog) {
    alcedo_tls::ensure_crypto_provider();
    let cert = rustls::pki_types::CertificateDer::from(
        include_bytes!("../tests/fixtures/test-server-cert.der").to_vec(),
    );
    let log = CommandLog::default();
    let port = spawn_server(cert.clone(), script, log.clone()).await;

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
    let client =
        ImapClient::from_session(session, "user@example.com".to_string(), capabilities, None);
    (client, log)
}

/// Start the server on a free loopback port and return the port.
#[expect(clippy::too_many_lines)]
async fn spawn_server(
    cert: rustls::pki_types::CertificateDer<'static>,
    script: Vec<(&'static str, Reply)>,
    log: CommandLog,
) -> u16 {
    // A throwaway key made with openssl for these tests only; it guards nothing.
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(
        include_bytes!("../tests/fixtures/test-server-key.der")
            .to_vec()
            .into(),
    );
    let server_config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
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
            let (tag, command) = (tag.to_string(), command.to_string());
            line.clear();
            log.push(&command);
            if let Some(len) = literal_len(&command) {
                read_literal(&mut tls, len).await;
            }
            let reply = if command.starts_with("LOGIN ") {
                Reply::Tagged("OK logged in".to_string())
            } else {
                match script.iter().find(|(start, _)| command.starts_with(start)) {
                    Some((_, reply)) => reply.clone(),
                    None => Reply::Tagged("BAD not in the script".to_string()),
                }
            };
            let answer = match reply {
                Reply::Tagged(text) => format!("{tag} {text}\r\n"),
                Reply::Answer { untagged, tagged } => {
                    format!("{}{tag} {tagged}\r\n", untagged_lines(&untagged))
                }
                Reply::Hangup => return,
                Reply::Close => {
                    let _ = tls.get_mut().shutdown().await;
                    return;
                }
                Reply::CutOff(untagged) => {
                    let lines = untagged_lines(&untagged);
                    tls.write_all(lines.as_bytes()).await.expect("answer");
                    tls.flush().await.expect("flush");
                    let _ = tls.get_mut().shutdown().await;
                    return;
                }
            };
            tls.write_all(answer.as_bytes()).await.expect("answer");
            tls.flush().await.expect("flush");
        }
    });
    port
}

/// The length of a synchronizing literal that ends `command` (`APPEND … {42}`).
fn literal_len(command: &str) -> Option<usize> {
    let open = command.strip_suffix('}')?.rfind('{')?;
    command[open + 1..command.len() - 1].parse().ok()
}

/// Accept a literal: send the continuation, then read its bytes and the CRLF
/// that ends the command.
async fn read_literal<S>(tls: &mut BufReader<S>, len: usize)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    tls.write_all(b"+ go ahead\r\n").await.expect("continue");
    tls.flush().await.expect("flush");
    let mut bytes = vec![0; len + 2];
    tls.read_exact(&mut bytes).await.expect("literal");
}
