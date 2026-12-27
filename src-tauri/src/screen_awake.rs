//! Keeps the screen on while music plays, when the listener asked for it.
//!
//! logind's `idle` inhibitor does not reach the screen: without a screensaver
//! service (MATE without mate-screensaver, plain window managers) the X server
//! blanks it by its own timer. This asks, each where it exists, the X server and
//! the desktop's screensaver and session manager. Each request also ends by
//! itself when Sonante's connection to its owner closes.

use crate::energy_inhibition::InhibitorBackend;
use gio::{prelude::*, BusType, DBusCallFlags, DBusConnection};
use std::ffi::{c_char, c_int, c_void};

const DBUS_TIMEOUT_MS: i32 = 3_000;
const APP: &str = "Sonante";
const REASON: &str = "Audio playback is active";
/// GNOME and MATE session managers: inhibit the idle state of the session.
const SESSION_INHIBIT_IDLE: u32 = 8;

#[derive(Clone, Copy)]
pub(crate) struct Service {
    pub name: &'static str,
    pub path: &'static str,
    pub interface: &'static str,
    pub release: &'static str,
    session_manager: bool,
}

pub(crate) const SERVICES: [Service; 2] = [
    Service { name: "org.freedesktop.ScreenSaver", path: "/org/freedesktop/ScreenSaver",
        interface: "org.freedesktop.ScreenSaver", release: "UnInhibit", session_manager: false },
    Service { name: "org.gnome.SessionManager", path: "/org/gnome/SessionManager",
        interface: "org.gnome.SessionManager", release: "Uninhibit", session_manager: true },
];

/// The X server's own screensaver, through libX11 and libXss loaded when needed.
pub(crate) struct XScreenSaver {
    display: *mut c_void,
    suspend: unsafe extern "C" fn(*mut c_void, c_int),
    flush: unsafe extern "C" fn(*mut c_void) -> c_int,
    close: unsafe extern "C" fn(*mut c_void) -> c_int,
}

unsafe fn symbol<T>(library: *mut c_void, name: &[u8]) -> Result<T, &'static str> {
    let address = libc::dlsym(library, name.as_ptr().cast::<c_char>());
    if address.is_null() {
        return Err("an X11 function is unavailable");
    }
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&address))
}

impl XScreenSaver {
    /// `display` is `None` for the session's own display.
    pub(crate) fn suspend_on(display: Option<&std::ffi::CStr>) -> Result<Self, &'static str> {
        if display.is_none() && std::env::var_os("DISPLAY").is_none_or(|value| value.is_empty()) {
            return Err("there is no X display");
        }
        // SAFETY: the signatures are those of Xlib and the XScreenSaver extension,
        // the libraries stay loaded, and this connection is used by one thread.
        unsafe {
            let x11 = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_NOW);
            let xss = libc::dlopen(c"libXss.so.1".as_ptr(), libc::RTLD_NOW);
            if x11.is_null() || xss.is_null() {
                return Err("libX11 or libXss is not installed");
            }
            let open: unsafe extern "C" fn(*const c_char) -> *mut c_void = symbol(x11, b"XOpenDisplay\0")?;
            let close: unsafe extern "C" fn(*mut c_void) -> c_int = symbol(x11, b"XCloseDisplay\0")?;
            let flush = symbol(x11, b"XFlush\0")?;
            let reset: unsafe extern "C" fn(*mut c_void) -> c_int = symbol(x11, b"XResetScreenSaver\0")?;
            let version: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_int =
                symbol(xss, b"XScreenSaverQueryVersion\0")?;
            let extension: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_int =
                symbol(xss, b"XScreenSaverQueryExtension\0")?;
            let suspend: unsafe extern "C" fn(*mut c_void, c_int) = symbol(xss, b"XScreenSaverSuspend\0")?;
            let connection = open(display.map_or(std::ptr::null(), |name| name.as_ptr()));
            if connection.is_null() {
                return Err("the X display did not open");
            }
            let (mut first, mut second) = (0, 0);
            // Suspending needs version 1.1 of the extension; asking an older server is an X error.
            if extension(connection, &mut first, &mut second) == 0
                || version(connection, &mut first, &mut second) == 0
                || (first, second) < (1, 1)
            {
                close(connection);
                return Err("the X server has no screensaver to suspend");
            }
            suspend(connection, 1);
            // A screen already blanked comes back when the music starts.
            reset(connection);
            let held = Self { display: connection, suspend, flush, close };
            (held.flush)(held.display);
            Ok(held)
        }
    }
}

impl Drop for XScreenSaver {
    fn drop(&mut self) {
        // SAFETY: the connection opened above, closed exactly once.
        unsafe {
            (self.suspend)(self.display, 0);
            (self.flush)(self.display);
            (self.close)(self.display);
        }
    }
}

struct Cookie {
    service: Service,
    owner: String,
    value: u32,
}

pub(crate) struct ScreenInhibitor {
    services: &'static [Service],
    connection: Option<DBusConnection>,
    x_display: bool,
    x: Option<XScreenSaver>,
    cookies: Vec<Cookie>,
}

impl Default for ScreenInhibitor {
    fn default() -> Self {
        Self { services: &SERVICES, connection: None, x_display: true, x: None, cookies: Vec::new() }
    }
}

fn call(connection: &DBusConnection, bus: &str, path: &str, interface: &str, method: &str,
    parameters: &gio::glib::Variant) -> Option<gio::glib::Variant> {
    connection.call_sync(Some(bus), path, interface, method, Some(parameters), None,
        DBusCallFlags::NO_AUTO_START, DBUS_TIMEOUT_MS, None::<&gio::Cancellable>).ok()
}

/// The current owner of a name; a service that is not running is never started.
fn owner_of(connection: &DBusConnection, name: &str) -> Option<String> {
    let reply = call(connection, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
        "GetNameOwner", &(name,).to_variant())?;
    reply.get::<(String,)>().map(|(owner,)| owner)
}

impl ScreenInhibitor {
    fn ask_services(&mut self) {
        if self.connection.is_none() {
            self.connection = gio::bus_get_sync(BusType::Session, None::<&gio::Cancellable>).ok();
        }
        let Some(connection) = self.connection.clone() else { return };
        for service in self.services {
            let Some(owner) = owner_of(&connection, service.name) else { continue };
            let parameters = if service.session_manager {
                (APP, 0_u32, REASON, SESSION_INHIBIT_IDLE).to_variant()
            } else {
                (APP, REASON).to_variant()
            };
            let cookie = call(&connection, &owner, service.path, service.interface, "Inhibit", &parameters)
                .and_then(|reply| reply.get::<(u32,)>());
            if let Some((value,)) = cookie {
                self.cookies.push(Cookie { service: *service, owner, value });
            }
        }
    }
}

impl InhibitorBackend for ScreenInhibitor {
    fn acquire(&mut self) -> Result<(), &'static str> {
        self.release();
        let x_error = match self.x_display.then(|| XScreenSaver::suspend_on(None)) {
            Some(Ok(held)) => { self.x = Some(held); None }
            Some(Err(error)) => Some(error),
            None => None,
        };
        self.ask_services();
        if self.x.is_none() && self.cookies.is_empty() {
            return Err(x_error.unwrap_or("no screensaver accepted the request"));
        }
        Ok(())
    }

    fn release(&mut self) {
        self.x = None;
        if let Some(connection) = &self.connection {
            for cookie in self.cookies.drain(..) {
                let _ = call(connection, &cookie.owner, cookie.service.path, cookie.service.interface,
                    cookie.service.release, &(cookie.value,).to_variant());
            }
        }
    }

    /// A screensaver that restarted forgot the request: everything is asked again.
    fn owner_is_current(&mut self) -> Result<bool, &'static str> {
        Ok(match &self.connection {
            Some(connection) => self.cookies.iter()
                .all(|cookie| owner_of(connection, cookie.service.name).as_deref() == Some(cookie.owner.as_str())),
            None => self.x.is_some(),
        })
    }
}

#[cfg(test)]
#[path = "screen_awake_tests.rs"]
mod tests;
