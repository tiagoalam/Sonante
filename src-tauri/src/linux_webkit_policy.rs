//! Startup-only WebKitGTK policy for the observed Linux 2.54 series.
//!
//! This is deliberately a runtime-version check. An environment value supplied
//! by the parent process always wins, including empty or false-looking values;
//! WebKit interprets that value according to its own semantics.

const COMPOSITING_ENV: &str = "WEBKIT_DISABLE_COMPOSITING_MODE";
const TEST_OVERRIDE_ENV: &str = "SONANTE_WEBKIT_COMPOSITING_TEST";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WebKitVersion {
    major: u32,
    minor: u32,
    micro: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PolicyDecision {
    PreserveExternal,
    ExperimentalTest,
    DisableFor254,
    KeepDefault,
    VersionUnavailable,
}

fn runtime_version() -> Option<WebKitVersion> {
    // These WebKitGTK getters report the linked runtime library version and do
    // not create a WebView or initialize GTK/WebKit subsystems.
    let major = unsafe { webkit2gtk::ffi::webkit_get_major_version() };
    let minor = unsafe { webkit2gtk::ffi::webkit_get_minor_version() };
    let micro = unsafe { webkit2gtk::ffi::webkit_get_micro_version() };
    (major != 0).then_some(WebKitVersion {
        major,
        minor,
        micro,
    })
}

fn decide(
    version: Option<WebKitVersion>,
    external_value: Option<&std::ffi::OsStr>,
    experimental_test: bool,
) -> PolicyDecision {
    if external_value.is_some() {
        return PolicyDecision::PreserveExternal;
    }
    if experimental_test {
        return PolicyDecision::ExperimentalTest;
    }
    match version {
        Some(WebKitVersion {
            major: 2,
            minor: 54,
            ..
        }) => PolicyDecision::DisableFor254,
        Some(_) => PolicyDecision::KeepDefault,
        None => PolicyDecision::VersionUnavailable,
    }
}

/// Apply the Linux workaround before Tauri, GTK, WebKit, or the application
/// worker threads are initialized. The policy is automatic only when the
/// linked runtime is 2.54.x and the parent environment did not set the knob.
pub(crate) fn apply_before_webkit_startup() {
    let version = runtime_version();
    let external_value = std::env::var_os(COMPOSITING_ENV);
    let experimental_test = std::env::var_os(TEST_OVERRIDE_ENV).as_deref()
        == Some(std::ffi::OsStr::new("1"));
    match decide(version, external_value.as_deref(), experimental_test) {
        PolicyDecision::PreserveExternal => {
            eprintln!("[WebKit] Runtime {}; preserving externally supplied {COMPOSITING_ENV}; experimental override {}.", version_label(version), if experimental_test { "active" } else { "inactive" });
        }
        PolicyDecision::ExperimentalTest => {
            eprintln!("[WebKit] Runtime {}; workaround not applied; experimental override active.", version_label(version));
        }
        PolicyDecision::DisableFor254 => {
            std::env::set_var(COMPOSITING_ENV, "1");
            if let Some(version) = version {
                eprintln!(
                    "[WebKit] Runtime {}.{}.{} detected; workaround applied; experimental override inactive.",
                    version.major, version.minor, version.micro
                );
            }
        }
        PolicyDecision::KeepDefault => {
            if let Some(version) = version {
                eprintln!(
                    "[WebKit] Runtime {}.{}.{} detected; workaround not applied; experimental override inactive.",
                    version.major, version.minor, version.micro
                );
            }
        }
        PolicyDecision::VersionUnavailable => {
            eprintln!("[WebKit] Runtime unavailable; workaround not applied; experimental override {}.", if experimental_test { "active" } else { "inactive" });
        }
    }
}

fn version_label(version: Option<WebKitVersion>) -> String {
    version.map(|v| format!("{}.{}.{}", v.major, v.minor, v.micro))
        .unwrap_or_else(|| "unavailable".into())
}

#[cfg(test)]
mod tests {
    use super::{decide, PolicyDecision, WebKitVersion};

    fn version(major: u32, minor: u32, micro: u32) -> Option<WebKitVersion> {
        Some(WebKitVersion {
            major,
            minor,
            micro,
        })
    }

    #[test]
    fn automatic_disable_is_limited_to_the_runtime_254_series() {
        for version in [
            version(2, 50, 4),
            version(2, 52, 0),
            version(2, 55, 0),
            version(3, 54, 2),
        ] {
            assert_eq!(decide(version, None, false), PolicyDecision::KeepDefault);
        }
        for version in [
            version(2, 54, 0),
            version(2, 54, 2),
            version(2, 54, 3),
            version(2, 54, 99),
        ] {
            assert_eq!(decide(version, None, false), PolicyDecision::DisableFor254);
        }
    }

    #[test]
    fn any_parent_supplied_value_takes_precedence_without_assuming_boolean_syntax() {
        for value in ["", "0", "false", "1", "anything"] {
            let external = std::ffi::OsStr::new(value);
            assert_eq!(
                decide(version(2, 54, 3), Some(external), false),
                PolicyDecision::PreserveExternal
            );
            assert_eq!(
                decide(version(2, 50, 4), Some(external), false),
                PolicyDecision::PreserveExternal
            );
        }
    }

    #[test]
    fn unavailable_runtime_version_never_triggers_a_global_fallback() {
        assert_eq!(decide(None, None, false), PolicyDecision::VersionUnavailable);
        assert_eq!(
            decide(None, Some(std::ffi::OsStr::new("0")), false),
            PolicyDecision::PreserveExternal
        );
    }

    #[test]
    fn experimental_override_skips_only_automatic_composition_policy() {
        assert_eq!(decide(version(2, 54, 5), None, true), PolicyDecision::ExperimentalTest);
        assert_eq!(decide(version(2, 50, 4), None, true), PolicyDecision::ExperimentalTest);
        assert_eq!(decide(version(2, 54, 5), Some(std::ffi::OsStr::new("1")), true), PolicyDecision::PreserveExternal);
        assert_eq!(decide(version(2, 54, 5), None, false), PolicyDecision::DisableFor254);
    }
}
