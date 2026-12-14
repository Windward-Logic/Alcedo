//! New-mail notifications on Linux: the freedesktop notification server
//! (`org.freedesktop.Notifications`) through a small hand-written zbus
//! proxy (spike S3).
//!
//! - The server's capabilities are read once per server: without `actions`
//!   only the banner click is offered; with `body-markup` the body (the
//!   subject, which the sender wrote) is escaped, so it can never become
//!   markup or a link.
//! - The server's ids stay here: the app speaks of this run's numbers only.
//! - A signal is taken only from the unique bus name that owns
//!   `org.freedesktop.Notifications` (the match rule, and again here), only
//!   for an id this run showed, and only with one of the fixed action keys
//!   (decision 12). A server that goes away takes its notifications along.
//! - A click's activation token goes to [`UsesActivation`] before the click
//!   reaches the app, so Copy and the banner can use it (spike S5).
//!
//! Never logged: a title, a body, an action label or a token (the title is
//! the sender's name, the body the subject or the code).
//!
//! **Ownership.** One worker task on the app's runtime owns the connection
//! and the [`Book`]; the seam only sends it commands, in order, so a
//! withdraw never overtakes the show it follows.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::notifying::{
    NotificationAction, NotificationEvent, NotificationRequest,
};
use futures_util::StreamExt as _;
use tokio::sync::mpsc;
use zbus::zvariant::Value;
use zbus::{Connection, MatchRule, Message, MessageStream, proxy};

use super::clipboard_claim::{TokenUse, UsesActivation};
use crate::platform::choose::APP_ID;
use crate::platform::{Notifier, NotifierCapabilities, PlatformSink};

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const APP_NAME: &str = "Alcedo";
/// The banner's own action key (the spec's name for a click on it).
const DEFAULT_KEY: &str = "default";

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications",
    gen_blocking = false
)]
trait Notifications {
    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;
    #[allow(clippy::too_many_arguments, reason = "the spec's method")]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;
    fn close_notification(&self, id: u32) -> zbus::Result<()>;
}

/// The seam: hands each call to the worker and returns at once.
pub struct FreedesktopNotifier {
    commands: mpsc::UnboundedSender<Command>,
    /// The worker writes it each time it meets a server.
    #[allow(
        dead_code,
        reason = "read by `Notifier::capabilities`, which nothing asks yet"
    )]
    capabilities: Arc<Mutex<NotifierCapabilities>>,
}

impl FreedesktopNotifier {
    /// Starts the worker on the app's runtime; it connects in the
    /// background, so start-up never waits on the bus.
    pub fn new(events: PlatformSink, activation: Arc<dyn UsesActivation>) -> Self {
        let (commands, received) = mpsc::unbounded_channel();
        let capabilities = Arc::new(Mutex::new(NotifierCapabilities::default()));
        tauri::async_runtime::spawn(run(received, events, activation, Arc::clone(&capabilities)));
        Self {
            commands,
            capabilities,
        }
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_err() {
            tracing::debug!("notification not sent: the notifier has stopped");
        }
    }
}

impl Notifier for FreedesktopNotifier {
    fn show(&mut self, notification: &NotificationRequest) {
        self.send(Command::Show(notification.clone()));
    }

    fn withdraw(&mut self, notification: u32) {
        self.send(Command::Withdraw(notification));
    }

    fn withdraw_all(&mut self) {
        self.send(Command::WithdrawAll);
    }

    fn capabilities(&self) -> NotifierCapabilities {
        *self
            .capabilities
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

enum Command {
    Show(NotificationRequest),
    Withdraw(u32),
    WithdrawAll,
}

/// What the server said it can draw (`GetCapabilities`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ServerCapabilities {
    has_actions: bool,
    has_body: bool,
    has_body_markup: bool,
}

impl ServerCapabilities {
    fn from_names(names: &[String]) -> Self {
        let has = |name: &str| names.iter().any(|offered| offered == name);
        Self {
            has_actions: has("actions"),
            has_body: has("body"),
            has_body_markup: has("body-markup"),
        }
    }

    fn for_the_app(self) -> NotifierCapabilities {
        NotifierCapabilities {
            shows_buttons: self.has_actions,
            shows_body: self.has_body,
        }
    }
}

/// One `Notify` call's text and choices. Holds the sender's name and the
/// subject: never log it.
#[derive(Debug, PartialEq, Eq)]
struct NotifyArgs {
    summary: String,
    body: String,
    /// Key, label, key, label, … as the spec lists them.
    actions: Vec<String>,
    /// The spec's urgency: 1 normal (the newest), 0 low (older ones).
    urgency: u8,
}

fn notify_args(request: &NotificationRequest, capabilities: ServerCapabilities) -> NotifyArgs {
    let body = if capabilities.has_body_markup {
        escape_markup(&request.body)
    } else {
        request.body.clone()
    };
    let mut actions = vec![DEFAULT_KEY.to_owned(), String::new()];
    if capabilities.has_actions {
        for action in &request.actions {
            let Some(label) = action.label() else {
                continue;
            };
            actions.push(action.key().to_owned());
            actions.push(label.to_owned());
        }
    }
    NotifyArgs {
        summary: request.title.clone(),
        body,
        actions,
        urgency: u8::from(request.is_prominent),
    }
}

/// The spec's body markup is a small XML subset: escaping its three
/// characters keeps any text plain.
fn escape_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            ch => out.push(ch),
        }
    }
    out
}

/// A signal from the bus, as read from its message.
#[derive(Debug, PartialEq, Eq)]
enum Signal {
    ActionInvoked { id: u32, key: String },
    ActivationToken { id: u32, token: String },
    Closed { id: u32 },
}

/// The sender's unique name and the signal, for the three signals of the
/// notification interface; `None` for anything else.
fn read_signal(message: &Message) -> Option<(Option<String>, Signal)> {
    let header = message.header();
    if header.interface().map(|name| name.as_str()) != Some(SERVICE) {
        return None;
    }
    let sender = header.sender().map(|name| name.to_string());
    let body = message.body();
    let signal = match header.member()?.as_str() {
        "ActionInvoked" => {
            let (id, key): (u32, String) = body.deserialize().ok()?;
            Signal::ActionInvoked { id, key }
        }
        "ActivationToken" => {
            let (id, token): (u32, String) = body.deserialize().ok()?;
            Signal::ActivationToken { id, token }
        }
        "NotificationClosed" => {
            let (id, _reason): (u32, u32) = body.deserialize().ok()?;
            Signal::Closed { id }
        }
        _ => return None,
    };
    Some((sender, signal))
}

/// What a signal means for the app.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    /// A click, with the token that came with it.
    Click {
        notification: u32,
        action: NotificationAction,
        token: Option<String>,
    },
    Closed {
        notification: u32,
    },
}

/// The notifications this run has on the current server, both ways, and
/// what is known of that server. Pure: the worker feeds it.
#[derive(Default)]
struct Book {
    capabilities: ServerCapabilities,
    /// The unique name that owns the service; `None` while there is none.
    owner: Option<String>,
    numbers: HashMap<u32, u32>,
    server_ids: HashMap<u32, u32>,
    /// The last activation token, by the server id it came for.
    token: Option<(u32, String)>,
}

impl Book {
    fn shown(&mut self, notification: u32, server_id: u32) {
        if let Some(old) = self.server_ids.insert(notification, server_id) {
            self.numbers.remove(&old);
        }
        self.numbers.insert(server_id, notification);
    }

    /// The server id to close for this run's number, now forgotten.
    fn take(&mut self, notification: u32) -> Option<u32> {
        let server_id = self.server_ids.remove(&notification)?;
        self.numbers.remove(&server_id);
        Some(server_id)
    }

    fn take_all(&mut self) -> Vec<u32> {
        self.numbers.clear();
        self.token = None;
        self.server_ids
            .drain()
            .map(|(_, server_id)| server_id)
            .collect()
    }

    /// A new owner (or none): what the old server showed is gone with it.
    /// Returns those numbers, for the app to forget.
    fn server_changed(
        &mut self,
        owner: Option<String>,
        capabilities: ServerCapabilities,
    ) -> Vec<u32> {
        self.owner = owner;
        self.capabilities = capabilities;
        self.token = None;
        self.numbers.clear();
        let mut gone: Vec<u32> = self.server_ids.drain().map(|(number, _)| number).collect();
        gone.sort_unstable();
        gone
    }

    fn hear(&mut self, sender: Option<&str>, signal: Signal) -> Option<Heard> {
        if sender.is_none() || sender != self.owner.as_deref() {
            tracing::debug!("a notification signal not from the notification server, ignored");
            return None;
        }
        match signal {
            Signal::ActivationToken { id, token } => {
                if self.numbers.contains_key(&id) {
                    self.token = Some((id, token));
                }
                None
            }
            Signal::ActionInvoked { id, key } => {
                let Some(&notification) = self.numbers.get(&id) else {
                    tracing::debug!(server_id = id, "a click on a notification not of this run");
                    return None;
                };
                let token = self
                    .token
                    .take()
                    .filter(|(for_id, _)| *for_id == id)
                    .map(|(_, token)| token);
                let Some(action) = NotificationAction::from_key(&key) else {
                    tracing::debug!(notification, "a click with an action key not of this app");
                    return None;
                };
                Some(Heard::Click {
                    notification,
                    action,
                    token,
                })
            }
            Signal::Closed { id } => {
                let notification = self.numbers.remove(&id)?;
                self.server_ids.remove(&notification);
                if self.token.as_ref().is_some_and(|(for_id, _)| *for_id == id) {
                    self.token = None;
                }
                Some(Heard::Closed { notification })
            }
        }
    }
}

/// The server, as the worker's calls need it (a test double stands in).
trait NotificationServer {
    async fn notify(&self, args: &NotifyArgs) -> zbus::Result<u32>;
    async fn close(&self, server_id: u32) -> zbus::Result<()>;
}

impl NotificationServer for NotificationsProxy<'_> {
    async fn notify(&self, args: &NotifyArgs) -> zbus::Result<u32> {
        let actions: Vec<&str> = args.actions.iter().map(String::as_str).collect();
        let hints = HashMap::from([
            ("urgency", Value::U8(args.urgency)),
            ("desktop-entry", Value::from(APP_ID)),
            ("category", Value::from("email.arrived")),
        ]);
        NotificationsProxy::notify(
            self,
            APP_NAME,
            0,
            APP_ID,
            &args.summary,
            &args.body,
            &actions,
            hints,
            -1,
        )
        .await
    }

    async fn close(&self, server_id: u32) -> zbus::Result<()> {
        self.close_notification(server_id).await
    }
}

/// Carries out one command against `server`, keeping `book` up to date.
async fn carry_out(server: &impl NotificationServer, book: &mut Book, command: Command) {
    match command {
        Command::Show(request) => {
            let args = notify_args(&request, book.capabilities);
            match server.notify(&args).await {
                Ok(server_id) => {
                    tracing::debug!(
                        notification = request.notification,
                        server_id,
                        "notification shown"
                    );
                    book.shown(request.notification, server_id);
                }
                Err(err) => tracing::warn!(%err, "the notification server refused a notification"),
            }
        }
        Command::Withdraw(notification) => {
            if let Some(server_id) = book.take(notification) {
                close(server, server_id).await;
            }
        }
        Command::WithdrawAll => {
            for server_id in book.take_all() {
                close(server, server_id).await;
            }
        }
    }
}

async fn close(server: &impl NotificationServer, server_id: u32) {
    // Already closed by the person or the server: nothing to do.
    if let Err(err) = server.close(server_id).await {
        tracing::debug!(%err, server_id, "closing a notification");
    }
}

/// Tells the app what a signal meant, the token first.
fn pass_on(heard: Heard, events: &PlatformSink, activation: &dyn UsesActivation) {
    let event = match heard {
        Heard::Click {
            notification,
            action,
            token,
        } => {
            if let Some(token) = token {
                activation.use_token(TokenUse::of(action), token);
            }
            NotificationEvent::Action {
                notification,
                action,
            }
        }
        Heard::Closed { notification } => NotificationEvent::Closed { notification },
    };
    events(PlatformEvent::Notification(event));
}

/// The worker: connects, then serves commands and signals until the seam
/// is dropped.
async fn run(
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: PlatformSink,
    activation: Arc<dyn UsesActivation>,
    capabilities_out: Arc<Mutex<NotifierCapabilities>>,
) {
    let bus = match Bus::connect().await {
        Ok(bus) => bus,
        Err(err) => {
            tracing::warn!(%err, "no session bus: new-mail notifications are off");
            return;
        }
    };
    let mut book = Book::default();
    let mut signals = bus
        .follow_server(&mut book, &capabilities_out)
        .await
        .signals;
    let mut owner_changes = match bus.owner_changes().await {
        Ok(changes) => Some(changes),
        Err(err) => {
            tracing::warn!(%err, "notification server changes will not be followed");
            None
        }
    };
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(command) => carry_out(&bus.proxy, &mut book, command).await,
                None => break,
            },
            Some(message) = next(&mut signals) => {
                let Some((sender, signal)) = message.ok().as_ref().and_then(read_signal) else {
                    continue;
                };
                if let Some(heard) = book.hear(sender.as_deref(), signal) {
                    pass_on(heard, &events, activation.as_ref());
                }
            }
            Some(_) = next(&mut owner_changes) => {
                let had_server = book.owner.is_some();
                let followed = bus.follow_server(&mut book, &capabilities_out).await;
                signals = followed.signals;
                tracing::info!(
                    had_server,
                    has_server = book.owner.is_some(),
                    gone = followed.gone.len(),
                    "the notification server changed"
                );
                for notification in followed.gone {
                    pass_on(Heard::Closed { notification }, &events, activation.as_ref());
                }
            }
        }
    }
}

/// The next item of a stream that may not exist (then: never).
async fn next<S: futures_util::Stream + Unpin>(stream: &mut Option<S>) -> Option<S::Item> {
    match stream {
        Some(stream) => stream.next().await,
        None => std::future::pending().await,
    }
}

/// A server followed: its signals (`None` while no server owns the name),
/// and this run's notifications that went away with the one before.
struct Followed {
    signals: Option<MessageStream>,
    gone: Vec<u32>,
}

struct Bus {
    connection: Connection,
    proxy: NotificationsProxy<'static>,
    dbus: zbus::fdo::DBusProxy<'static>,
}

impl Bus {
    async fn connect() -> zbus::Result<Self> {
        let connection = Connection::session().await?;
        let proxy = NotificationsProxy::builder(&connection)
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        let dbus = zbus::fdo::DBusProxy::new(&connection).await?;
        Ok(Self {
            connection,
            proxy,
            dbus,
        })
    }

    /// Reads the server's owner and capabilities into `book`, forgetting
    /// what an earlier server showed, and follows its signals.
    async fn follow_server(
        &self,
        book: &mut Book,
        capabilities_out: &Mutex<NotifierCapabilities>,
    ) -> Followed {
        // Asking first may start a server the bus knows how to start.
        let capabilities = match self.proxy.get_capabilities().await {
            Ok(names) => ServerCapabilities::from_names(&names),
            Err(err) => {
                tracing::info!(%err, "no notification server answers");
                ServerCapabilities::default()
            }
        };
        let owner = match SERVICE.try_into() {
            Ok(name) => self
                .dbus
                .get_name_owner(name)
                .await
                .ok()
                .map(|owner| owner.to_string()),
            Err(_) => None,
        };
        *capabilities_out
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = capabilities.for_the_app();
        tracing::debug!(
            has_server = owner.is_some(),
            buttons = capabilities.has_actions,
            markup = capabilities.has_body_markup,
            "notification server"
        );
        let gone = book.server_changed(owner.clone(), capabilities);
        let signals = match owner {
            Some(owner) => self.signals_from(&owner).await,
            None => None,
        };
        Followed { signals, gone }
    }

    /// The server's signals, from its unique name only.
    async fn signals_from(&self, owner: &str) -> Option<MessageStream> {
        let stream = match signal_rule(owner) {
            Ok(rule) => MessageStream::for_match_rule(rule, &self.connection, Some(64)).await,
            Err(err) => Err(err),
        };
        stream
            .inspect_err(|err| tracing::warn!(%err, "notification clicks will not be heard"))
            .ok()
    }

    async fn owner_changes(&self) -> zbus::Result<zbus::fdo::NameOwnerChangedStream> {
        self.dbus
            .receive_name_owner_changed_with_args(&[(0, SERVICE)])
            .await
    }
}

/// Signals of the notification interface from `owner` alone, so a signal
/// another program sends never reaches the app (spike S3's spoof test).
fn signal_rule(owner: &str) -> zbus::Result<MatchRule<'static>> {
    Ok(MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(owner.to_owned())?
        .interface(SERVICE)?
        .path(PATH)?
        .build())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const SERVER: &str = ":1.4";

    fn request(notification: u32, actions: Vec<NotificationAction>) -> NotificationRequest {
        NotificationRequest {
            notification,
            title: "Carol Nguyen".into(),
            body: "Lunch on Friday?".into(),
            actions,
            is_prominent: true,
        }
    }

    fn full() -> ServerCapabilities {
        ServerCapabilities::from_names(&["actions".into(), "body".into()])
    }

    /// The server's side, recorded: what the worker asked of it.
    #[derive(Default)]
    struct RecordingServer {
        notified: RefCell<Vec<NotifyArgs>>,
        closed: RefCell<Vec<u32>>,
        next_id: RefCell<u32>,
    }

    impl NotificationServer for RecordingServer {
        async fn notify(&self, args: &NotifyArgs) -> zbus::Result<u32> {
            self.notified.borrow_mut().push(NotifyArgs {
                summary: args.summary.clone(),
                body: args.body.clone(),
                actions: args.actions.clone(),
                urgency: args.urgency,
            });
            let mut id = self.next_id.borrow_mut();
            *id += 10;
            Ok(*id)
        }

        async fn close(&self, server_id: u32) -> zbus::Result<()> {
            self.closed.borrow_mut().push(server_id);
            Ok(())
        }
    }

    fn book_on(owner: &str, capabilities: ServerCapabilities) -> Book {
        let mut book = Book::default();
        book.server_changed(Some(owner.into()), capabilities);
        book
    }

    fn click(id: u32, key: &str) -> Signal {
        Signal::ActionInvoked {
            id,
            key: key.into(),
        }
    }

    #[test]
    fn a_notification_shows_the_sender_and_subject_with_its_buttons() {
        let args = notify_args(
            &request(
                1,
                vec![NotificationAction::MarkRead, NotificationAction::Delete],
            ),
            full(),
        );
        assert_eq!(args.summary, "Carol Nguyen");
        assert_eq!(args.body, "Lunch on Friday?");
        assert_eq!(
            args.actions,
            [
                "default",
                "",
                "mark-read",
                "Mark as read",
                "delete",
                "Delete"
            ]
        );
        assert_eq!(args.urgency, 1);
    }

    #[test]
    fn older_mail_is_shown_at_low_urgency() {
        let mut older = request(2, vec![]);
        older.is_prominent = false;
        assert_eq!(notify_args(&older, full()).urgency, 0);
    }

    #[test]
    fn a_server_without_buttons_gets_only_the_banner_click() {
        let only_body = ServerCapabilities::from_names(&["body".into()]);
        let args = notify_args(&request(1, vec![NotificationAction::Copy]), only_body);
        assert_eq!(args.actions, ["default", ""]);
        assert!(!only_body.for_the_app().shows_buttons);
    }

    #[test]
    fn a_subject_is_never_markup_on_a_server_that_reads_markup() {
        let markup = ServerCapabilities::from_names(&["body".into(), "body-markup".into()]);
        let mut hostile = request(1, vec![]);
        hostile.body = "<a href=\"https://evil.example\">Pay</a> & <b>now</b>".into();
        assert_eq!(
            notify_args(&hostile, markup).body,
            "&lt;a href=\"https://evil.example\"&gt;Pay&lt;/a&gt; &amp; &lt;b&gt;now&lt;/b&gt;"
        );
        // A server that shows plain text gets it as it is.
        assert_eq!(notify_args(&hostile, full()).body, hostile.body);
    }

    #[test]
    fn a_click_is_taken_only_from_the_server_for_a_notification_of_this_run() {
        let mut book = book_on(SERVER, full());
        book.shown(3, 41);
        assert_eq!(
            book.hear(Some(":1.99"), click(41, "delete")),
            None,
            "another program"
        );
        assert_eq!(book.hear(None, click(41, "delete")), None, "no sender");
        assert_eq!(
            book.hear(Some(SERVER), click(42, "delete")),
            None,
            "not this run's"
        );
        assert_eq!(
            book.hear(Some(SERVER), click(41, "reply")),
            None,
            "not this app's key"
        );
        assert_eq!(
            book.hear(Some(SERVER), click(41, "delete")),
            Some(Heard::Click {
                notification: 3,
                action: NotificationAction::Delete,
                token: None,
            })
        );
    }

    #[test]
    fn a_click_brings_the_token_the_server_sent_for_it() {
        let mut book = book_on(SERVER, full());
        book.shown(1, 11);
        book.shown(2, 12);
        let token = |id, token: &str| Signal::ActivationToken {
            id,
            token: token.into(),
        };
        assert_eq!(book.hear(Some(":1.99"), token(11, "spoofed")), None);
        assert_eq!(book.hear(Some(SERVER), token(11, "for-11")), None);
        assert_eq!(
            book.hear(Some(SERVER), click(11, "copy")),
            Some(Heard::Click {
                notification: 1,
                action: NotificationAction::Copy,
                token: Some("for-11".into()),
            })
        );
        // A token is used once, and never for another notification.
        book.hear(Some(SERVER), token(11, "again"));
        let Some(Heard::Click { token, .. }) = book.hear(Some(SERVER), click(12, "default")) else {
            panic!("the click on 12");
        };
        assert_eq!(token, None);
    }

    #[test]
    fn a_closed_notification_is_forgotten() {
        let mut book = book_on(SERVER, full());
        book.shown(5, 51);
        assert_eq!(
            book.hear(Some(SERVER), Signal::Closed { id: 51 }),
            Some(Heard::Closed { notification: 5 })
        );
        assert_eq!(book.hear(Some(SERVER), click(51, "default")), None);
        assert_eq!(book.take(5), None, "nothing left to close");
    }

    #[test]
    fn a_new_server_drops_what_the_old_one_showed() {
        let mut book = book_on(SERVER, full());
        book.shown(2, 21);
        book.shown(1, 11);
        assert_eq!(book.server_changed(Some(":1.8".into()), full()), [1, 2]);
        assert_eq!(
            book.hear(Some(SERVER), click(11, "default")),
            None,
            "the old server"
        );
        assert_eq!(
            book.hear(Some(":1.8"), click(11, "default")),
            None,
            "an old id"
        );
        assert_eq!(
            book.server_changed(None, ServerCapabilities::default()),
            Vec::<u32>::new()
        );
    }

    #[tokio::test]
    async fn withdrawing_closes_the_servers_own_id() {
        let server = RecordingServer::default();
        let mut book = book_on(SERVER, full());
        carry_out(&server, &mut book, Command::Show(request(1, vec![]))).await;
        carry_out(&server, &mut book, Command::Show(request(2, vec![]))).await;
        carry_out(&server, &mut book, Command::Withdraw(1)).await;
        assert_eq!(*server.closed.borrow(), [10]);
        carry_out(&server, &mut book, Command::Withdraw(1)).await;
        assert_eq!(*server.closed.borrow(), [10], "already withdrawn");
        carry_out(&server, &mut book, Command::Show(request(3, vec![]))).await;
        carry_out(&server, &mut book, Command::WithdrawAll).await;
        let mut closed = server.closed.borrow().clone();
        closed.sort_unstable();
        assert_eq!(closed, [10, 20, 30]);
        assert_eq!(server.notified.borrow().len(), 3);
    }

    #[tokio::test]
    async fn the_servers_ids_never_reach_the_app() {
        let server = RecordingServer::default();
        let mut book = book_on(SERVER, full());
        carry_out(&server, &mut book, Command::Show(request(7, vec![]))).await;
        assert_eq!(
            book.hear(Some(SERVER), click(10, "default")),
            Some(Heard::Click {
                notification: 7,
                action: NotificationAction::Default,
                token: None,
            })
        );
    }

    #[test]
    fn a_click_reaches_the_app_after_its_token_was_handed_on() {
        #[derive(Default)]
        struct Handoff(Mutex<Vec<String>>);
        impl UsesActivation for Handoff {
            fn use_token(&self, token_use: TokenUse, token: String) {
                self.0
                    .lock()
                    .unwrap()
                    .push(format!("{token_use:?} {token}"));
            }
        }
        let log = Arc::new(Handoff::default());
        let order = Arc::clone(&log);
        let events: PlatformSink = Arc::new(move |event| {
            order.0.lock().unwrap().push(format!("{event:?}"));
        });
        pass_on(
            Heard::Click {
                notification: 4,
                action: NotificationAction::Copy,
                token: Some("t".into()),
            },
            &events,
            log.as_ref(),
        );
        let log = log.0.lock().unwrap();
        assert_eq!(log[0], "Clipboard t");
        assert!(log[1].contains("Copy"), "{}", log[1]);
    }

    #[test]
    fn only_the_three_signals_of_the_interface_are_read() {
        let message = |member: &str, body: &(u32, String)| {
            Message::signal(PATH, SERVICE, member)
                .unwrap()
                .sender(SERVER)
                .unwrap()
                .build(body)
                .unwrap()
        };
        assert_eq!(
            read_signal(&message("ActionInvoked", &(3, "copy".into()))),
            Some((Some(SERVER.into()), click(3, "copy")))
        );
        assert_eq!(
            read_signal(&message("ActivationToken", &(3, "t".into()))),
            Some((
                Some(SERVER.into()),
                Signal::ActivationToken {
                    id: 3,
                    token: "t".into()
                }
            ))
        );
        let closed = Message::signal(PATH, SERVICE, "NotificationClosed")
            .unwrap()
            .sender(SERVER)
            .unwrap()
            .build(&(3u32, 2u32))
            .unwrap();
        assert_eq!(
            read_signal(&closed),
            Some((Some(SERVER.into()), Signal::Closed { id: 3 }))
        );
        assert_eq!(read_signal(&message("Other", &(3, "x".into()))), None);
        let elsewhere = Message::signal(PATH, "org.example.Other", "ActionInvoked")
            .unwrap()
            .build(&(3u32, "copy"))
            .unwrap();
        assert_eq!(read_signal(&elsewhere), None);
        let wrong_shape = Message::signal(PATH, SERVICE, "ActionInvoked")
            .unwrap()
            .build(&("copy",))
            .unwrap();
        assert_eq!(read_signal(&wrong_shape), None);
    }
}
