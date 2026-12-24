"""A fake notification server and tray watcher for the e2e private bus.

Run only inside desktop/e2e/private-session.sh (it refuses otherwise):
the headless GNOME Shell offers neither org.freedesktop.Notifications nor
org.kde.StatusNotifierWatcher, so the app's real D-Bus code talks to this.
e2e/run-e2e.sh starts it after its sandbox check and stops it on exit; it
also quits on its own when its parent goes.

  python3 -I fake-desktop-bus.py RECORD_FILE

It owns:
  - org.freedesktop.Notifications: GetCapabilities = actions, body;
    Notify and CloseNotification are recorded (a close is answered with
    NotificationClosed, reason 3, as the spec says).
  - org.kde.StatusNotifierWatcher: registrations are recorded; an item whose
    owner leaves the bus is recorded as unregistered.
  - dev.alcedo.E2E.FakeDesktop: the control interface below.
  - org.freedesktop.portal.Desktop, only when ALCEDO_E2E_COLOR_SCHEME is
    "light" or "dark": the Settings portal's color-scheme, which the window
    toolkit reads to follow the desktop's light or dark choice. Without the
    variable no portal exists, as before.
and records every com.canonical.Unity.LauncherEntry Update signal.

Each record is one JSON line in RECORD_FILE with "kind" and "t" (seconds,
monotonic): owned, name-lost, notify, close-notification, tray-register,
tray-host, tray-unregister, launcher, item-activated, menu-event, close-keys.

The tests call the control interface on /dev/alcedo/E2E
(webdriver.mjs fakeDesktop(), or gdbus call --session ...):
  InvokeAction(u id, s key)            emits ActionInvoked from the server's name
  EmitActivationToken(u id, s token)   emits ActivationToken from the server's name
  Close(u id, u reason)                emits NotificationClosed from the server's name
  ActivateItem(s service, s path)      calls the item's Activate(0, 0); answers at
                                       once, the outcome is an item-activated record
  MenuEvent(s service, s menu, i id)   calls the menu's Event(id, "clicked"); answers
                                       at once, the outcome is a menu-event record
  MenuLabels(s service, s menu) -> as  the menu's top-level items, "id:label"
  Items() -> as                        registered items, "service path"
  SetColorScheme(u scheme)             the fake desktop's color-scheme (1 dark,
                                       2 light) and its SettingChanged signal
  MovePointer(i dx, i dy)              moves the pointer by that much, through the
                                       headless shell's RemoteDesktop
  Click(i button)                      clicks where the pointer is (evdev codes)
  HoldButton(i button)                 presses that button and keeps it down
  ReleaseButton(i button)              lets it go again
  CloseFocusedWindow()                 presses Alt+F4 through the headless shell's
                                       org.gnome.Mutter.RemoteDesktop: a real close
                                       request to the window with the keyboard

To add a control method: one function with @control(ins, outs) below. Its
name is the method's; ins and outs list one D-Bus type per argument; it gets
(fake, reply, *args) and must call reply(*outs) or reply.error(text) once,
now or later. Nothing else in this file changes.
"""
import json
import os
import sys
import time

from gi.repository import Gio, GLib

NOTIFY_XML = """
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="GetCapabilities"><arg type="as" direction="out"/></method>
    <method name="Notify">
      <arg type="s" name="app_name" direction="in"/>
      <arg type="u" name="replaces_id" direction="in"/>
      <arg type="s" name="app_icon" direction="in"/>
      <arg type="s" name="summary" direction="in"/>
      <arg type="s" name="body" direction="in"/>
      <arg type="as" name="actions" direction="in"/>
      <arg type="a{sv}" name="hints" direction="in"/>
      <arg type="i" name="expire_timeout" direction="in"/>
      <arg type="u" name="id" direction="out"/>
    </method>
    <method name="CloseNotification"><arg type="u" name="id" direction="in"/></method>
    <method name="GetServerInformation">
      <arg type="s" direction="out"/><arg type="s" direction="out"/>
      <arg type="s" direction="out"/><arg type="s" direction="out"/>
    </method>
    <signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
    <signal name="ActionInvoked"><arg type="u"/><arg type="s"/></signal>
    <signal name="ActivationToken"><arg type="u"/><arg type="s"/></signal>
  </interface>
</node>
"""

WATCHER_XML = """
<node>
  <interface name="org.kde.StatusNotifierWatcher">
    <method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
    <method name="RegisterStatusNotifierHost"><arg type="s" direction="in"/></method>
    <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
    <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
    <property name="ProtocolVersion" type="i" access="read"/>
    <signal name="StatusNotifierItemRegistered"><arg type="s"/></signal>
    <signal name="StatusNotifierItemUnregistered"><arg type="s"/></signal>
    <signal name="StatusNotifierHostRegistered"/>
  </interface>
</node>
"""

PORTAL_XML = """
<node>
  <interface name="org.freedesktop.portal.Settings">
    <method name="Read">
      <arg type="s" direction="in"/><arg type="s" direction="in"/>
      <arg type="v" direction="out"/>
    </method>
    <signal name="SettingChanged"><arg type="s"/><arg type="s"/><arg type="v"/></signal>
  </interface>
</node>
"""

PORTAL_NAME = "org.freedesktop.portal.Desktop"
PORTAL_PATH = "/org/freedesktop/portal/desktop"
PORTAL_IFACE = "org.freedesktop.portal.Settings"
APPEARANCE = "org.freedesktop.appearance"
NOTIFY_NAME = "org.freedesktop.Notifications"
NOTIFY_PATH = "/org/freedesktop/Notifications"
NOTIFY_IFACE = "org.freedesktop.Notifications"
WATCHER_NAME = "org.kde.StatusNotifierWatcher"
WATCHER_PATH = "/StatusNotifierWatcher"
WATCHER_IFACE = "org.kde.StatusNotifierWatcher"
CONTROL_NAME = "dev.alcedo.E2E.FakeDesktop"
CONTROL_PATH = "/dev/alcedo/E2E"
CONTROL_IFACE = "dev.alcedo.E2E.FakeDesktop"
# How long a call into the app may take before it counts as failed.
CALL_TIMEOUT_MS = 5000

# name -> (in types, out types, function); filled by @control.
CONTROLS = {}


def control(ins, outs):
    """Make the function below a method of the control interface."""

    def add(function):
        CONTROLS[function.__name__] = (ins, outs, function)
        return function

    return add


class Reply:
    """Answers one control call, once."""

    def __init__(self, invocation, outs):
        self.invocation = invocation
        self.outs = outs

    def __call__(self, *values):
        if self.outs:
            self.invocation.return_value(GLib.Variant(f"({''.join(self.outs)})", values))
        else:
            self.invocation.return_value(None)

    def error(self, text):
        self.invocation.return_dbus_error("dev.alcedo.E2E.Failed", text)


class Fake:
    def __init__(self, bus, record_path):
        self.input_session = None
        self.bus = bus
        self.record_file = open(record_path, "a", buffering=1)
        self.next_id = 1
        self.items = {}  # "service path" -> owner's unique name
        self.watches = {}  # unique name -> watch id
        self.color_scheme = 1 if os.environ.get("ALCEDO_E2E_COLOR_SCHEME") == "dark" else 2

    def record(self, kind, **fields):
        fields["kind"] = kind
        fields["t"] = round(time.monotonic(), 3)
        self.record_file.write(json.dumps(fields, sort_keys=True, default=str) + "\n")

    def emit(self, path, iface, name, args):
        self.bus.emit_signal(None, path, iface, name, args)

    def emit_notification_signal(self, name, signature, args):
        # From this connection, which owns org.freedesktop.Notifications: the
        # app takes these signals only from that owner.
        self.emit(NOTIFY_PATH, NOTIFY_IFACE, name, GLib.Variant(signature, args))

    def call_app(self, service, path, iface, method, args, done):
        """Call into the app without blocking this loop; done(result, error)."""

        def finished(bus, result):
            try:
                done(bus.call_finish(result), None)
            except GLib.Error as error:
                done(None, error.message)

        self.bus.call(service, path, iface, method, args, None, Gio.DBusCallFlags.NONE,
                      CALL_TIMEOUT_MS, None, finished)

    # org.freedesktop.Notifications
    def notify_call(self, conn, sender, path, iface, method, params, invocation):
        if method == "GetCapabilities":
            invocation.return_value(GLib.Variant("(as)", (["actions", "body"],)))
        elif method == "GetServerInformation":
            invocation.return_value(GLib.Variant("(ssss)", ("fake", "alcedo-e2e", "0", "1.2")))
        elif method == "Notify":
            app, replaces, icon, summary, body, actions, hints, timeout = params.unpack()
            nid = replaces or self.next_id
            if not replaces:
                self.next_id += 1
            self.record("notify", id=nid, sender=sender, app=app, icon=icon, summary=summary,
                        body=body, actions=actions, hints=sorted(hints),
                        urgency=hints.get("urgency"), desktop_entry=hints.get("desktop-entry"),
                        timeout=timeout)
            invocation.return_value(GLib.Variant("(u)", (nid,)))
        elif method == "CloseNotification":
            (nid,) = params.unpack()
            self.record("close-notification", id=nid, sender=sender)
            invocation.return_value(None)
            self.emit_notification_signal("NotificationClosed", "(uu)", (nid, 3))

    # org.kde.StatusNotifierWatcher
    def watcher_call(self, conn, sender, path, iface, method, params, invocation):
        (arg,) = params.unpack()
        if method == "RegisterStatusNotifierItem":
            # ksni sends its bus name, or an object path when it owns no name.
            service, item_path = (sender, arg) if arg.startswith("/") else (arg, "/StatusNotifierItem")
            key = f"{service} {item_path}"
            self.items[key] = sender
            if sender not in self.watches:
                self.watches[sender] = Gio.bus_watch_name_on_connection(
                    self.bus, sender, Gio.BusNameWatcherFlags.NONE, None, self.owner_vanished)
            self.record("tray-register", service=service, path=item_path, sender=sender)
            invocation.return_value(None)
            self.emit(WATCHER_PATH, WATCHER_IFACE, "StatusNotifierItemRegistered",
                      GLib.Variant("(s)", (key,)))
        else:
            self.record("tray-host", arg=arg)
            invocation.return_value(None)

    def watcher_get(self, conn, sender, path, iface, prop):
        if prop == "RegisteredStatusNotifierItems":
            return GLib.Variant("as", list(self.items))
        if prop == "IsStatusNotifierHostRegistered":
            return GLib.Variant("b", True)
        return GLib.Variant("i", 0)

    def owner_vanished(self, conn, name):
        for key in [k for k, owner in self.items.items() if owner == name]:
            del self.items[key]
            self.record("tray-unregister", item=key)
            self.emit(WATCHER_PATH, WATCHER_IFACE, "StatusNotifierItemUnregistered",
                      GLib.Variant("(s)", (key,)))
        watch = self.watches.pop(name, None)
        if watch is not None:
            Gio.bus_unwatch_name(watch)

    # org.freedesktop.portal.Settings (the color-scheme only)
    def portal_call(self, conn, sender, path, iface, method, params, invocation):
        namespace, key = params.unpack()
        if (namespace, key) != (APPEARANCE, "color-scheme"):
            invocation.return_dbus_error("org.freedesktop.portal.Error.NotFound", "no such setting")
            return
        # The portal answers a variant inside a variant, as the real one does.
        invocation.return_value(GLib.Variant(
            "(v)", (GLib.Variant("v", GLib.Variant("u", self.color_scheme)),)))

    # com.canonical.Unity.LauncherEntry (a signal, not a name)
    def launcher_update(self, conn, sender, path, iface, signal_name, params):
        uri, props = params.unpack()
        self.record("launcher", sender=sender, path=path, uri=uri, props=props)

    # dev.alcedo.E2E.FakeDesktop
    def control_call(self, conn, sender, path, iface, method, params, invocation):
        _, outs, function = CONTROLS[method]
        reply = Reply(invocation, outs)
        try:
            function(self, reply, *params.unpack())
        except GLib.Error as error:
            reply.error(error.message)


@control(["u", "s"], [])
def InvokeAction(fake, reply, nid, key):
    fake.emit_notification_signal("ActionInvoked", "(us)", (nid, key))
    reply()


@control(["u", "s"], [])
def EmitActivationToken(fake, reply, nid, token):
    fake.emit_notification_signal("ActivationToken", "(us)", (nid, token))
    reply()


@control(["u", "u"], [])
def Close(fake, reply, nid, reason):
    fake.emit_notification_signal("NotificationClosed", "(uu)", (nid, reason))
    reply()


@control(["s", "s"], [])
def ActivateItem(fake, reply, service, item_path):
    def done(_, error):
        fake.record("item-activated", service=service, path=item_path, error=error)

    fake.call_app(service, item_path, "org.kde.StatusNotifierItem", "Activate",
                  GLib.Variant("(ii)", (0, 0)), done)
    reply()


@control(["s", "s", "i"], [])
def MenuEvent(fake, reply, service, menu, item):
    # An item like "Quit" may end the app before it answers: the outcome is
    # a record, not this call's answer.
    def done(_, error):
        fake.record("menu-event", service=service, menu=menu, item=item, error=error)

    fake.call_app(service, menu, "com.canonical.dbusmenu", "Event",
                  GLib.Variant("(isvu)", (item, "clicked", GLib.Variant("i", 0), 0)), done)
    reply()


@control(["s", "s"], ["as"])
def MenuLabels(fake, reply, service, menu):
    def done(result, error):
        if error is not None:
            reply.error(error)
            return
        _, (_, _, children) = result.unpack()
        reply([f"{child[0]}:{child[1].get('label', '')}" for child in children])

    fake.call_app(service, menu, "com.canonical.dbusmenu", "GetLayout",
                  GLib.Variant("(iias)", (0, 1, ["label"])), done)


@control(["u"], [])
def SetColorScheme(fake, reply, scheme):
    fake.color_scheme = scheme
    fake.emit(PORTAL_PATH, PORTAL_IFACE, "SettingChanged", GLib.Variant(
        "(ssv)", (APPEARANCE, "color-scheme", GLib.Variant("u", scheme))))
    fake.record("color-scheme", scheme=scheme)
    reply()


@control([], ["as"])
def Items(fake, reply):
    reply(list(fake.items))


def send_input(fake, events):
    # (notification, arguments) pairs, sent through the headless shell to
    # whatever has the keyboard or the pointer, a native menu too. Mutter's
    # session belongs to the connection that made it: this one. It is kept for
    # the whole run: the shell has no pointer until a session makes one, and
    # takes it away again on Stop, before a window has heard of it. Mutter
    # never calls back here, so waiting is safe.
    name, root = "org.gnome.Mutter.RemoteDesktop", "/org/gnome/Mutter/RemoteDesktop"

    def call(path, iface, method, args=None, out=None):
        return fake.bus.call_sync(name, path, iface, method, args, out,
                                  Gio.DBusCallFlags.NONE, CALL_TIMEOUT_MS, None)

    keys = name + ".Session"
    if fake.input_session is None:
        (session,) = call(root, name, "CreateSession", None, GLib.VariantType("(o)")).unpack()
        call(session, keys, "Start")
        fake.input_session = session
    for notification, arguments in events:
        call(fake.input_session, keys, notification, arguments)


def key(keysym, pressed):
    return "NotifyKeyboardKeysym", GLib.Variant("(ub)", (keysym, pressed))


@control(["i", "i"], [])
def MovePointer(fake, reply, dx, dy):
    send_input(fake, (("NotifyPointerMotionRelative", GLib.Variant("(dd)", (dx, dy))),))
    reply()


@control(["i"], [])
def Click(fake, reply, button):
    send_input(fake, tuple(("NotifyPointerButton", GLib.Variant("(ib)", (button, pressed)))
                           for pressed in (True, False)))
    reply()


@control(["i"], [])
def HoldButton(fake, reply, button):
    send_input(fake, (("NotifyPointerButton", GLib.Variant("(ib)", (button, True))),))
    reply()


@control(["i"], [])
def ReleaseButton(fake, reply, button):
    send_input(fake, (("NotifyPointerButton", GLib.Variant("(ib)", (button, False))),))
    reply()


@control([], [])
def CloseFocusedWindow(fake, reply):
    # WebDriver cannot ask the window manager to close a window (its close
    # only ends the webview), so press Alt+F4 as a person would.
    alt_l, f4 = 0xFFE9, 0xFFC1
    send_input(fake, (key(alt_l, True), key(f4, True), key(f4, False), key(alt_l, False)))
    fake.record("close-keys")
    reply()


def control_xml():
    methods = []
    for name, (ins, outs, _) in CONTROLS.items():
        args = "".join(f'<arg type="{t}" direction="in"/>' for t in ins)
        args += "".join(f'<arg type="{t}" direction="out"/>' for t in outs)
        methods.append(f'<method name="{name}">{args}</method>')
    return f'<node><interface name="{CONTROL_IFACE}">{"".join(methods)}</interface></node>'


def register(bus, path, xml, call, get=None):
    info = Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0]
    # PyGObject 3.50 has the closures2 form; older ones only the deprecated one.
    if hasattr(bus, "register_object_with_closures2"):
        bus.register_object_with_closures2(path, info, call, get, None)
    else:
        bus.register_object(path, info, call, get, None)


def own(bus, name, fake):
    # No ALLOW_REPLACEMENT: a later owner (the shell) cannot take the name away.
    Gio.bus_own_name_on_connection(
        bus, name, Gio.BusNameOwnerFlags.DO_NOT_QUEUE,
        lambda *_: fake.record("owned", name=name),
        lambda *_: fake.record("name-lost", name=name))


def main():
    box = os.environ.get("ALCEDO_E2E_SANDBOX", "")
    address = os.environ.get("DBUS_SESSION_BUS_ADDRESS", "")
    if not box or not os.path.isdir(box) or f"path={box}/" not in address:
        sys.exit("fake-desktop-bus: run it inside e2e/private-session.sh")
    if len(sys.argv) != 2:
        sys.exit("usage: fake-desktop-bus.py RECORD_FILE")
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    fake = Fake(bus, sys.argv[1])
    register(bus, NOTIFY_PATH, NOTIFY_XML, fake.notify_call)
    register(bus, WATCHER_PATH, WATCHER_XML, fake.watcher_call, fake.watcher_get)
    register(bus, CONTROL_PATH, control_xml(), fake.control_call)
    names = [NOTIFY_NAME, WATCHER_NAME, CONTROL_NAME]
    if os.environ.get("ALCEDO_E2E_COLOR_SCHEME") in ("light", "dark"):
        register(bus, PORTAL_PATH, PORTAL_XML, fake.portal_call)
        names.append(PORTAL_NAME)
    bus.signal_subscribe(None, "com.canonical.Unity.LauncherEntry", "Update", None, None,
                         Gio.DBusSignalFlags.NONE, fake.launcher_update)
    for name in names:
        own(bus, name, fake)
    loop = GLib.MainLoop()
    # SIGTERM (run-e2e.sh's stop) ends it at once; every record is already
    # written, line by line. Never outlive the run that started it, however that run ends.
    parent = os.getppid()
    GLib.timeout_add_seconds(1, lambda: os.getppid() == parent or loop.quit() or False)
    loop.run()


if __name__ == "__main__":
    main()
