use super::*;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex},
    thread,
    time::Duration,
};

struct PrivateBus(Child);

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn connect(address: &str) -> DBusConnection {
    DBusConnection::for_address_sync(address,
        gio::DBusConnectionFlags::AUTHENTICATION_CLIENT | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
        None, None::<&gio::Cancellable>).unwrap()
}

const FAKES: [Service; 2] = [
    Service { name: "org.example.Sonante.ScreenSaver", ..SERVICES[0] },
    Service { name: "org.example.Sonante.SessionManager", ..SERVICES[1] },
];

/// Owns one fake name on the private bus and writes down what it is asked.
fn serve(address: String, service: Service, calls: Arc<Mutex<Vec<String>>>, stop: Arc<AtomicBool>) -> thread::JoinHandle<()> {
    let (ready, started) = mpsc::channel();
    let handle = thread::spawn(move || {
        let context = gio::glib::MainContext::new();
        context.with_thread_default(|| {
            let connection = connect(&address);
            connection.call_sync(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", "org.freedesktop.DBus",
                "RequestName", Some(&(service.name, 0_u32).to_variant()), None, DBusCallFlags::NONE,
                DBUS_TIMEOUT_MS, None::<&gio::Cancellable>).unwrap();
            let inhibit = if service.session_manager { "susu" } else { "ss" };
            let arguments: String = inhibit.chars().map(|kind| format!("<arg type='{kind}' direction='in'/>")).collect();
            let node = gio::DBusNodeInfo::for_xml(&format!(
                "<node><interface name='{}'><method name='Inhibit'>{arguments}<arg type='u' direction='out'/></method>\
                 <method name='{}'><arg type='u' direction='in'/></method></interface></node>",
                service.interface, service.release)).unwrap();
            let label = service.name.rsplit('.').next().unwrap();
            let registration = connection.register_object(service.path, &node.lookup_interface(service.interface).unwrap(),
                move |_, _, _, _, method, parameters, invocation| {
                    calls.lock().unwrap().push(format!("{label} {method} {}", parameters.print(false)));
                    let reply = (method == "Inhibit").then(|| (7_u32,).to_variant());
                    invocation.return_value(reply.as_ref());
                },
                |_, _, _, _, _| ().to_variant(), |_, _, _, _, _, _| false).unwrap();
            ready.send(()).unwrap();
            while !stop.load(Ordering::Acquire) {
                context.iteration(false);
                thread::sleep(Duration::from_millis(1));
            }
            connection.unregister_object(registration).unwrap();
            connection.close_sync(None::<&gio::Cancellable>).unwrap();
        }).unwrap();
    });
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    handle
}

#[test]
fn each_screen_service_that_runs_is_asked_and_told_when_it_ends() {
    let Ok(mut child) = Command::new("dbus-daemon").args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        eprintln!("skipping private D-Bus integration test: dbus-daemon is unavailable");
        return;
    };
    let mut address = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut address).unwrap();
    let _bus = PrivateBus(child);
    let address = address.trim().to_owned();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut backend = ScreenInhibitor { services: &FAKES, connection: Some(connect(&address)), x_display: false,
        x: None, cookies: Vec::new() };

    // Nothing is running: the request fails, stays retryable and starts no service.
    assert!(backend.acquire().is_err());

    let (stop_saver, stop_session) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let saver = serve(address.clone(), FAKES[0], calls.clone(), stop_saver.clone());
    backend.acquire().unwrap();
    assert_eq!(backend.owner_is_current(), Ok(true));
    backend.release();
    let session = serve(address.clone(), FAKES[1], calls.clone(), stop_session.clone());
    backend.acquire().unwrap();
    assert_eq!(*calls.lock().unwrap(), [
        "ScreenSaver Inhibit ('Sonante', 'Audio playback is active')",
        "ScreenSaver UnInhibit (7,)",
        "ScreenSaver Inhibit ('Sonante', 'Audio playback is active')",
        "SessionManager Inhibit ('Sonante', 0, 'Audio playback is active', 8)",
    ]);

    // One of them leaves: the request is no longer whole.
    stop_saver.store(true, Ordering::Release);
    saver.join().unwrap();
    assert_eq!(backend.owner_is_current(), Ok(false));
    backend.release();
    assert_eq!(calls.lock().unwrap().last().unwrap(), "SessionManager Uninhibit (7,)");
    stop_session.store(true, Ordering::Release);
    session.join().unwrap();
}

/// Needs a virtual X server: `Xvfb :99` and `SONANTE_TEST_XVFB=:99`. Never the session's display.
#[test]
#[ignore = "needs a disposable X server"]
fn the_x_server_does_not_blank_while_the_request_is_held() {
    #[repr(C)]
    struct Info { window: u64, state: c_int, kind: c_int, til_or_since: u64, idle: u64, mask: u64 }
    let name = std::ffi::CString::new(std::env::var("SONANTE_TEST_XVFB").expect("SONANTE_TEST_XVFB")).unwrap();
    // SAFETY: Xlib signatures on a connection used only by this test.
    unsafe {
        let x11 = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_NOW);
        let xss = libc::dlopen(c"libXss.so.1".as_ptr(), libc::RTLD_NOW);
        let open: unsafe extern "C" fn(*const c_char) -> *mut c_void = symbol(x11, b"XOpenDisplay\0").unwrap();
        let root: unsafe extern "C" fn(*mut c_void) -> u64 = symbol(x11, b"XDefaultRootWindow\0").unwrap();
        let set: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int) -> c_int = symbol(x11, b"XSetScreenSaver\0").unwrap();
        let reset: unsafe extern "C" fn(*mut c_void) -> c_int = symbol(x11, b"XResetScreenSaver\0").unwrap();
        let flush: unsafe extern "C" fn(*mut c_void) -> c_int = symbol(x11, b"XFlush\0").unwrap();
        let query: unsafe extern "C" fn(*mut c_void, u64, *mut Info) -> c_int = symbol(xss, b"XScreenSaverQueryInfo\0").unwrap();
        let observer = open(name.as_ptr());
        assert!(!observer.is_null());
        set(observer, 2, 0, 1, 1);
        reset(observer);
        flush(observer);
        let blanked = || {
            let mut info = std::mem::zeroed::<Info>();
            assert_ne!(query(observer, root(observer), &mut info), 0);
            info.state == 1
        };
        thread::sleep(Duration::from_secs(4));
        assert!(blanked(), "the server blanks by itself");

        let held = XScreenSaver::suspend_on(Some(&name)).unwrap();
        thread::sleep(Duration::from_millis(200));
        assert!(!blanked(), "the request brings the screen back");
        thread::sleep(Duration::from_secs(5));
        assert!(!blanked(), "and keeps it on past the timeout");

        drop(held);
        thread::sleep(Duration::from_secs(5));
        assert!(blanked(), "after the request ends the server blanks again");

        // A process that dies without releasing: its connection closes and takes the request along.
        let held = XScreenSaver::suspend_on(Some(&name)).unwrap();
        (held.close)(held.display);
        std::mem::forget(held);
        thread::sleep(Duration::from_secs(5));
        assert!(blanked(), "closing the connection is enough");
    }
}
