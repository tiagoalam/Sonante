//! Local-only transition control for the disposable CachyOS homologation build.
use crate::config::CoordinatedAudioMode;
use std::{
    fs,
    io::{Read, Write},
    os::unix::{fs::{FileTypeExt, MetadataExt, PermissionsExt}, net::{UnixListener, UnixStream}},
    path::{Path, PathBuf},
    sync::OnceLock,
    thread,
    time::Duration,
};
use tauri::AppHandle;

const SOCKET_NAME: &str = "sonante-homologation.sock";
static SOCKET_PATH: OnceLock<PathBuf> = OnceLock::new();

fn runtime_socket_path() -> Result<PathBuf, String> {
    let raw = std::env::var_os("XDG_RUNTIME_DIR").ok_or("HOMOLOGATION_RUNTIME_DIR_MISSING")?;
    let directory = PathBuf::from(raw);
    if !directory.is_absolute() || directory.components().any(|component| matches!(component, std::path::Component::ParentDir | std::path::Component::CurDir)) {
        return Err("HOMOLOGATION_RUNTIME_DIR_UNTRUSTED".into());
    }
    let metadata = fs::symlink_metadata(&directory).map_err(|_| "HOMOLOGATION_RUNTIME_DIR_UNTRUSTED")?;
    if !metadata.is_dir() || metadata.file_type().is_symlink()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.mode() & 0o022 != 0
    {
        return Err("HOMOLOGATION_RUNTIME_DIR_UNTRUSTED".into());
    }
    Ok(directory.join(SOCKET_NAME))
}

fn remove_owned_stale_socket(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("HOMOLOGATION_SOCKET_UNTRUSTED".into()),
        Ok(metadata) if metadata.file_type().is_socket() && metadata.uid() == unsafe { libc::geteuid() } => {
            fs::remove_file(path).map_err(|_| "HOMOLOGATION_SOCKET_UNTRUSTED".into())
        }
        Ok(_) => Err("HOMOLOGATION_SOCKET_UNTRUSTED".into()),
    }
}

pub(crate) fn start(app: AppHandle) -> Result<(), String> {
    let path = runtime_socket_path()?;
    remove_owned_stale_socket(&path)?;
    let listener = UnixListener::bind(&path).map_err(|_| "HOMOLOGATION_SOCKET_UNAVAILABLE")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
        .map_err(|_| "HOMOLOGATION_SOCKET_UNAVAILABLE")?;
    let metadata = fs::symlink_metadata(&path).map_err(|_| "HOMOLOGATION_SOCKET_UNAVAILABLE")?;
    if !metadata.file_type().is_socket() || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.mode() & 0o777 != 0o600
    {
        let _ = fs::remove_file(&path);
        return Err("HOMOLOGATION_SOCKET_UNTRUSTED".into());
    }
    listener.set_nonblocking(true).map_err(|_| "HOMOLOGATION_SOCKET_UNAVAILABLE")?;
    SOCKET_PATH.set(path).map_err(|_| "HOMOLOGATION_SOCKET_UNAVAILABLE")?;
    thread::Builder::new().name("sonante-homologation-control".into()).spawn(move || loop {
        match listener.accept() {
            Ok((stream, _)) => serve_one(app.clone(), stream),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }).map_err(|_| "HOMOLOGATION_SOCKET_UNAVAILABLE")?;
    Ok(())
}

fn serve_one(app: AppHandle, mut stream: UnixStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut bytes = Vec::with_capacity(32);
    loop {
        let mut byte = [0u8; 1];
        match stream.read(&mut byte) {
            Ok(1) if byte[0] == b'\n' => break,
            Ok(1) if bytes.len() < 64 && byte[0].is_ascii() => bytes.push(byte[0]),
            _ => { let _ = stream.write_all(b"ERROR:invalid_request\n"); return; }
        }
    }
    let command = match std::str::from_utf8(&bytes) {
        Ok(value) => value,
        Err(_) => { let _ = stream.write_all(b"ERROR:invalid_request\n"); return; }
    };
    let request = match command {
        "direct" => Some((CoordinatedAudioMode::Direct, None)),
        "equalizer" => Some((CoordinatedAudioMode::Equalizer, None)),
        "equalizer-authorize-native-dsd" => Some((CoordinatedAudioMode::Equalizer, Some(true))),
        "equalizer-reject-native-dsd" => Some((CoordinatedAudioMode::Equalizer, Some(false))),
        _ => None,
    };
    let Some((mode, dsd_policy)) = request else { let _ = stream.write_all(b"ERROR:invalid_request\n"); return; };
    let result = tauri::async_runtime::block_on(
        crate::equalizer_commands::coordinate_audio_mode(app, mode, dsd_policy),
    );
    match result {
        Ok(()) => { let _ = stream.write_all(b"OK\n"); }
        Err(error) => {
            let code = crate::shared_dsp::diagnostics::safe_error_code(&error);
            let _ = writeln!(stream, "ERROR:{code}");
        }
    }
}

pub(crate) fn remove_socket() {
    let Some(path) = SOCKET_PATH.get() else { return; };
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_socket() && metadata.uid() == unsafe { libc::geteuid() } {
            let _ = fs::remove_file(path);
        }
    }
}
