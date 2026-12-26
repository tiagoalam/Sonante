//! Fixed, package-owned Linux resources. No environment/PATH/resource-directory override.
//! Development overrides remain in their existing debug-only callers.
use sha2::{Digest, Sha256};
use std::{fs::{self, File, OpenOptions}, io::{Read, Seek, SeekFrom},
    os::unix::fs::{MetadataExt, OpenOptionsExt}, path::{Path, PathBuf}};

#[cfg(any(test, not(feature = "homologation-package")))]
const ROOT: &str = "/usr/lib/sonante/runtimes/v1";
#[cfg(any(test, all(not(feature = "homologation-package"), any(debug_assertions, feature = "experimental-package"))))]
#[cfg(target_arch = "x86_64")]
const MANIFEST: &[u8] = include_bytes!("../../packaging/private-runtimes.json");
#[cfg(any(test, all(not(feature = "homologation-package"), any(debug_assertions, feature = "experimental-package"))))]
#[cfg(target_arch = "aarch64")]
const MANIFEST: &[u8] = include_bytes!("../../packaging/aarch64-private-runtimes.json");
#[cfg(all(not(debug_assertions), not(any(feature = "homologation-package", feature = "experimental-package")), target_arch = "x86_64", not(any(feature = "arch-runtime-profile", feature = "rpm-runtime-profile"))))]
const DISTRIBUTION_MANIFEST: &[u8] = include_bytes!("../../packaging/distribution-0.9.3/x86_64.runtime.json");
#[cfg(all(not(debug_assertions), not(any(feature = "homologation-package", feature = "experimental-package")), target_arch = "x86_64", feature = "arch-runtime-profile"))]
const DISTRIBUTION_MANIFEST: &[u8] = include_bytes!("../../packaging/distribution-0.9.3/x86_64-arch.runtime.json");
#[cfg(all(not(debug_assertions), not(any(feature = "homologation-package", feature = "experimental-package")), target_arch = "x86_64", feature = "rpm-runtime-profile"))]
const DISTRIBUTION_MANIFEST: &[u8] = include_bytes!("../../packaging/distribution-0.9.3/x86_64-fedora.runtime.json");
#[cfg(all(feature = "arch-runtime-profile", feature = "rpm-runtime-profile"))]
compile_error!("Arch and Fedora runtime profiles are mutually exclusive");
#[cfg(all(feature = "rpm-runtime-profile", not(target_arch = "x86_64")))]
compile_error!("The Fedora runtime profile is qualified only for x86_64");
#[cfg(all(not(debug_assertions), not(any(feature = "homologation-package", feature = "experimental-package")), target_arch = "aarch64"))]
const DISTRIBUTION_MANIFEST: &[u8] = include_bytes!("../../packaging/distribution-0.9.3/aarch64.runtime.json");

#[cfg(all(feature = "homologation-package", target_arch = "x86_64"))]
const HOMOLOGATION_MANIFEST: &[u8] = include_bytes!("../../packaging/homologation-runtimes.json");
#[cfg(all(feature = "homologation-package", target_arch = "x86_64"))]
const HOMOLOGATION_MANIFEST_SHA256: &str =
    "678d83d0cb6e781b71c4414d1b9e1109271e54cf220c57ea6e51e714a0c556d8";
#[cfg(all(feature = "homologation-package", target_arch = "aarch64", not(feature = "homologation-distribution-engines")))]
const HOMOLOGATION_MANIFEST: &[u8] = include_bytes!("../../packaging/aarch64-homologation-runtimes.json");
#[cfg(all(feature = "homologation-package", target_arch = "aarch64", not(feature = "homologation-distribution-engines")))]
const HOMOLOGATION_MANIFEST_SHA256: &str =
    "add6a1ea35c331a054f33b55b924e02ae170529a5970809a27dcad30b747a356";
#[cfg(all(feature = "homologation-distribution-engines", target_arch = "aarch64"))]
const HOMOLOGATION_MANIFEST: &[u8] = include_bytes!("../../packaging/distribution-0.9.3/aarch64.runtime.json");
#[cfg(all(feature = "homologation-distribution-engines", target_arch = "aarch64"))]
const HOMOLOGATION_MANIFEST_SHA256: &str =
    "e3d8b23445256df6e46706987b62a25627f77f71faeb1b354bb4b729ecc2f3e0";
#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(all(debug_assertions, target_arch = "x86_64"))]
const ARCH_DEV_MANIFEST: &[u8] =
    include_bytes!("../../packaging/qualified-0.5.4/ubuntu-arch.runtime.json");
#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(all(debug_assertions, target_arch = "x86_64"))]
const ARCH_TARGET_DEV_MANIFEST: &[u8] =
    include_bytes!("../../packaging/arch-private-runtimes.json");
#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(all(debug_assertions, target_arch = "x86_64"))]
const FEDORA_DEV_MANIFEST: &[u8] =
    include_bytes!("../../packaging/qualified-0.5.4/fedora.runtime.json");
#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(all(debug_assertions, target_arch = "x86_64"))]
const ARCH_DEV_MANIFEST_SHA256: &str =
    "673414a1db7b860dfe47240d210bbcd91c3e0169eb8d6025f05d41cdfbae2bf4";
#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(all(debug_assertions, target_arch = "x86_64"))]
const ARCH_TARGET_DEV_MANIFEST_SHA256: &str =
    "ef267928eeaf150fc3df8eb6d3381dcac8d6fd9e798f61c1769fb84d158beb61";
#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(all(debug_assertions, target_arch = "x86_64"))]
const FEDORA_DEV_MANIFEST_SHA256: &str =
    "d6ac0c69f22c1c2dfba168a3cac208acc73962f01cbbb3eba666333bd17f5300";
const LIMIT: u64 = 256 * 1024 * 1024;
const MISSING: &str = "SONANTE_RUNTIME_MISSING";
const UNTRUSTED: &str = "SONANTE_RUNTIME_UNTRUSTED";
pub(crate) const QUALIFIED_DEV_RUNTIME_ROOT_ENV: &str = "SONANTE_064_QUALIFIED_MPD_RUNTIME_ROOT";

#[derive(Clone, Copy)]
pub(crate) enum Kind { Direct, Eq, Camilla }
impl Kind {
    fn name(self) -> &'static str {
        match self { Self::Direct => "mpd-direct", Self::Eq => "mpd-eq", Self::Camilla => "camilladsp" }
    }
}

fn trusted(meta: &fs::Metadata, owner: u32, directory: bool) -> bool {
    meta.uid() == owner && meta.mode() & 0o6022 == 0
        && if directory { meta.is_dir() } else { meta.is_file() && meta.nlink() == 1 }
}

fn open(path: &Path, owner: u32, executable: bool) -> Result<File, String> {
    let file = OpenOptions::new().read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { MISSING } else { UNTRUSTED })?;
    let meta = file.metadata().map_err(|_| UNTRUSTED)?;
    if !trusted(&meta, owner, false) || meta.len() == 0 || meta.len() > LIMIT
        || (executable && meta.mode() & 0o111 == 0) { return Err(UNTRUSTED.into()); }
    Ok(file)
}

#[cfg(any(test, not(feature = "homologation-package")))]
fn trusted_manifests() -> Result<&'static [&'static [u8]], String> {
    #[cfg(all(debug_assertions, target_arch = "x86_64"))]
    {
        // Keep the existing x86_64 package and explicitly pinned developer
        // profiles unchanged. ARM64 trusts only its exact embedded manifest.
        if format!("{:x}", Sha256::digest(ARCH_DEV_MANIFEST)) != ARCH_DEV_MANIFEST_SHA256
            || format!("{:x}", Sha256::digest(ARCH_TARGET_DEV_MANIFEST))
                != ARCH_TARGET_DEV_MANIFEST_SHA256
            || format!("{:x}", Sha256::digest(FEDORA_DEV_MANIFEST)) != FEDORA_DEV_MANIFEST_SHA256
        {
            return Err(UNTRUSTED.into());
        }
        return Ok(&[
            MANIFEST,
            ARCH_DEV_MANIFEST,
            ARCH_TARGET_DEV_MANIFEST,
            FEDORA_DEV_MANIFEST,
        ]);
    }
    #[cfg(all(debug_assertions, target_arch = "aarch64"))]
    {
        return Ok(&[MANIFEST]);
    }
    #[cfg(all(debug_assertions, not(any(target_arch = "x86_64", target_arch = "aarch64"))))]
    {
        Err(UNTRUSTED.into())
    }
    #[cfg(all(not(debug_assertions), any(feature = "homologation-package", feature = "experimental-package")))]
    {
        Ok(&[MANIFEST])
    }
    #[cfg(all(not(debug_assertions), not(any(feature = "homologation-package", feature = "experimental-package"))))]
    {
        Ok(&[DISTRIBUTION_MANIFEST])
    }
}

fn manifest_machine(parsed: &serde_json::Value) -> Result<u16, String> {
    let target = parsed["target"].as_str().ok_or(UNTRUSTED)?;
    #[cfg(target_arch = "x86_64")]
    let (expected_target, expected_arch, machine) = ("x86_64-unknown-linux-gnu", "x86_64", 62u16);
    #[cfg(target_arch = "aarch64")]
    let (expected_target, expected_arch, machine) = ("aarch64-unknown-linux-gnu", "aarch64", 183u16);
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    return Err(UNTRUSTED.into());

    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    {
        if target != expected_target {
            return Err(UNTRUSTED.into());
        }
        if let Some(declared_arch) = parsed.get("architecture") {
            if declared_arch.as_str() != Some(expected_arch) {
                return Err(UNTRUSTED.into());
            }
        }
        Ok(machine)
    }
}

#[cfg(any(test, not(feature = "homologation-package")))]
fn verify_at(root: &Path, kind: Kind, owner: u32) -> Result<PathBuf, String> {
    verify_at_with_manifests(root, kind, owner, trusted_manifests()?)
}

fn verify_at_with_manifests(
    root: &Path,
    kind: Kind,
    owner: u32,
    allowed_manifests: &[&[u8]],
) -> Result<PathBuf, String> {
    let max_manifest_size = allowed_manifests
        .iter()
        .map(|manifest| manifest.len())
        .max()
        .ok_or(UNTRUSTED)?;
    let mut manifest = Vec::new();
    open(&root.join("manifest.json"), owner, false)?
        .take(max_manifest_size as u64 + 1)
        .read_to_end(&mut manifest)
        .map_err(|_| UNTRUSTED)?;
    let trusted_manifest = allowed_manifests
        .iter()
        .copied()
        .find(|candidate| *candidate == manifest.as_slice())
        .ok_or(UNTRUSTED)?;
    let parsed: serde_json::Value =
        serde_json::from_slice(trusted_manifest).map_err(|_| UNTRUSTED)?;
    let machine = manifest_machine(&parsed)?;
    let expected = parsed["binaries"][kind.name()].as_str().ok_or(UNTRUSTED)?;
    let path = root.join(kind.name());
    verify_file(&path, expected, owner, true, machine)?;
    let resources = parsed["resources"][kind.name()].as_object().ok_or(UNTRUSTED)?;
    for (name, value) in resources {
        let relative = Path::new(name);
        if relative.is_absolute() || relative.components().any(|v| !matches!(v, std::path::Component::Normal(_))) {
            return Err(UNTRUSTED.into());
        }
        let file = root.join(relative);
        for parent in file.parent().ok_or(UNTRUSTED)?.ancestors().take_while(|p| p.starts_with(root)) {
            let meta=fs::symlink_metadata(parent).map_err(|_| UNTRUSTED)?;
            if !trusted(&meta, owner, true) { return Err(UNTRUSTED.into()); }
        }
        verify_file(&file, value.as_str().ok_or(UNTRUSTED)?, owner, false, machine)?;
    }
    Ok(path)
}

fn verify_elf_architecture(file: &mut File, expected_machine: u16, required: bool) -> Result<(), String> {
    let mut ident = [0u8; 4];
    let read = file.read(&mut ident).map_err(|_| UNTRUSTED)?;
    let is_elf = read == ident.len() && ident == *b"\x7fELF";
    if !is_elf {
        file.seek(SeekFrom::Start(0)).map_err(|_| UNTRUSTED)?;
        return if required { Err(UNTRUSTED.into()) } else { Ok(()) };
    }
    let mut rest = [0u8; 16];
    file.read_exact(&mut rest).map_err(|_| UNTRUSTED)?;
    file.seek(SeekFrom::Start(0)).map_err(|_| UNTRUSTED)?;
    if rest[0] != 2 || rest[1] != 1 || rest[2] != 1
        || u16::from_le_bytes([rest[14], rest[15]]) != expected_machine
    {
        return Err(UNTRUSTED.into());
    }
    Ok(())
}

fn verify_file(
    path: &Path,
    expected: &str,
    owner: u32,
    executable: bool,
    machine: u16,
) -> Result<(), String> {
    let mut file = open(path, owner, executable)?;
    verify_elf_architecture(&mut file, machine, executable)?;
    let before = file.metadata().map_err(|_| UNTRUSTED)?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    let mut total = 0;
    loop {
        let n = file.read(&mut buffer).map_err(|_| UNTRUSTED)?;
        if n == 0 { break; }
        total += n as u64;
        if total > LIMIT { return Err(UNTRUSTED.into()); }
        hash.update(&buffer[..n]);
    }
    let after = file.metadata().map_err(|_| UNTRUSTED)?;
    if total != before.len() || before.len() != after.len()
        || (before.mtime(),before.mtime_nsec(),before.ctime(),before.ctime_nsec())
            != (after.mtime(),after.mtime_nsec(),after.ctime(),after.ctime_nsec())
        || format!("{:x}", hash.finalize()) != expected { return Err(UNTRUSTED.into()); }
    Ok(())
}

#[cfg(any(test, not(feature = "homologation-package")))]
fn validate_root_ancestry(root: &Path, owner: u32) -> Result<(), String> {
    if !root.is_absolute()
        || root.components().any(|component| {
            matches!(component, std::path::Component::ParentDir | std::path::Component::CurDir)
        })
    {
        return Err(UNTRUSTED.into());
    }
    for parent in root.ancestors() {
        let meta = fs::symlink_metadata(parent)
            .map_err(|error| if error.kind() == std::io::ErrorKind::NotFound {
                MISSING
            } else {
                UNTRUSTED
            })?;
        if !trusted(&meta, owner, true) {
            return Err(UNTRUSTED.into());
        }
    }
    Ok(())
}

#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(all(debug_assertions, target_os = "linux"))]
fn validate_development_root_ancestry(root: &Path, owner: u32) -> Result<(), String> {
    if !root.is_absolute()
        || root.components().any(|component| {
            matches!(component, std::path::Component::ParentDir | std::path::Component::CurDir)
        })
    {
        return Err(UNTRUSTED.into());
    }
    for parent in root.ancestors() {
        let meta = fs::symlink_metadata(parent).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                MISSING
            } else {
                UNTRUSTED
            }
        })?;
        if !meta.is_dir()
            || meta.file_type().is_symlink()
            || meta.mode() & 0o6022 != 0
            || (parent == root && meta.uid() != owner)
        {
            return Err(UNTRUSTED.into());
        }
    }
    Ok(())
}

#[cfg(any(test, not(feature = "homologation-package")))]
#[cfg(all(debug_assertions, target_os = "linux"))]
fn verify_development_root_with_manifests(
    root: &Path,
    kind: Kind,
    owner: u32,
    allowed_manifests: &[&[u8]],
) -> Result<PathBuf, String> {
    validate_development_root_ancestry(root, owner)?;
    verify_at_with_manifests(root, kind, owner, allowed_manifests)
}

#[cfg(all(debug_assertions, target_os = "linux", not(feature = "homologation-package")))]
pub(crate) fn resolve_development_root(
    kind: Kind,
    configured: &std::ffi::OsStr,
) -> Result<PathBuf, String> {
    let root = PathBuf::from(configured);
    verify_development_root_with_manifests(
        &root,
        kind,
        unsafe { libc::geteuid() },
        trusted_manifests()?,
    )
}

#[cfg(all(feature = "homologation-package", target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn validate_homologation_root_ancestry(root: &Path, owner: u32) -> Result<(), String> {
    if !root.is_absolute()
        || root.components().any(|component| {
            matches!(component, std::path::Component::ParentDir | std::path::Component::CurDir)
        })
    {
        return Err(UNTRUSTED.into());
    }
    for parent in root.ancestors() {
        let meta = fs::symlink_metadata(parent).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound { MISSING } else { UNTRUSTED }
        })?;
        if !meta.is_dir() || meta.file_type().is_symlink() || meta.mode() & 0o6022 != 0
            || (parent == root && meta.uid() != owner)
        {
            return Err(UNTRUSTED.into());
        }
    }
    Ok(())
}

#[cfg(all(feature = "homologation-package", target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
pub(crate) fn homologation_runtime_root() -> Result<PathBuf, String> {
    let executable = std::env::current_exe().map_err(|_| UNTRUSTED)?;
    let mut parent = executable.parent().ok_or(UNTRUSTED)?;
    loop {
        let candidate = parent.join("target/sonante-homologation-runtime");
        match fs::symlink_metadata(&candidate) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => return Ok(candidate),
            Ok(_) => return Err(UNTRUSTED.into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(UNTRUSTED.into()),
        }
        parent = parent.parent().ok_or(MISSING)?;
    }
}

#[cfg(all(feature = "homologation-package", target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
pub(crate) fn resolve_homologation(kind: Kind) -> Result<PathBuf, String> {
    if format!("{:x}", Sha256::digest(HOMOLOGATION_MANIFEST)) != HOMOLOGATION_MANIFEST_SHA256 {
        return Err(UNTRUSTED.into());
    }
    let root = homologation_runtime_root()?;
    let owner = unsafe { libc::geteuid() };
    validate_homologation_root_ancestry(&root, owner)?;
    verify_at_with_manifests(&root, kind, owner, &[HOMOLOGATION_MANIFEST])
}

#[cfg(any(test, not(feature = "homologation-package")))]
fn configured_root(
    experimental_package: bool,
    configured: Option<std::ffi::OsString>,
) -> Result<PathBuf, String> {
    if !experimental_package {
        return Ok(PathBuf::from(ROOT));
    }
    let raw = configured.ok_or(MISSING)?;
    let root = PathBuf::from(raw);
    validate_root_ancestry(&root, 0)?;
    Ok(root)
}

#[cfg(not(feature = "homologation-package"))]
pub(crate) fn resolve(kind: Kind) -> Result<PathBuf, String> {
    if !cfg!(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))) { return Err(MISSING.into()); }
    let root = configured_root(
        cfg!(feature = "experimental-package"),
        std::env::var_os("SONANTE_EXPERIMENTAL_RUNTIME_ROOT"),
    )?;
    // Root-owned immutable ancestry prevents replacement between verification and spawn.
    // A package upgrade can still replace a file: MPD's owned-child hash check remains active.
    validate_root_ancestry(&root, 0)?;
    verify_at(&root, kind, 0)
}

#[cfg(not(feature = "homologation-package"))]
pub(crate) fn release(kind: Kind, override_name: &str) -> Result<PathBuf, String> {
    if std::env::var_os(override_name).is_some() {
        return Err("SONANTE_RUNTIME_OVERRIDE_FORBIDDEN".into());
    }
    resolve(kind)
}

pub(crate) fn configure_camilla(command: &mut std::process::Command, runtime_root: &Path) {
    let qualified_development_bundle = cfg!(debug_assertions)
        && std::env::var_os(QUALIFIED_DEV_RUNTIME_ROOT_ENV).is_some();
    if !cfg!(debug_assertions) || qualified_development_bundle {
        // Isolate this client DLL from MPD: Shared ALSA must load its host-matched client.
        // Scope only this owned client, never the user's PipeWire daemon/config.
        // A qualified debug bundle uses this same bundled client and module set.
        command.env("LD_LIBRARY_PATH",runtime_root.join("lib/camilla"))
            .env("PIPEWIRE_MODULE_DIR",runtime_root.join("lib/pipewire-0.3"))
            .env("SPA_PLUGIN_DIR",runtime_root.join("lib/spa-0.2"))
            .env("PIPEWIRE_CONFIG_DIR",runtime_root.join("share/pipewire"))
            .env_remove("PIPEWIRE_CONFIG_NAME");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(feature = "homologation-package", target_arch = "x86_64"))]
    #[test]
    fn homologation_manifest_is_pinned_and_keeps_official_direct_and_camilla() {
        assert_eq!(sha256(HOMOLOGATION_MANIFEST), HOMOLOGATION_MANIFEST_SHA256);
        let parsed: serde_json::Value = serde_json::from_slice(HOMOLOGATION_MANIFEST).unwrap();
        assert_eq!(parsed["binaries"]["mpd-direct"].as_str(), Some("63b9906909ee2781860c2f8acbe29b527351a28d22bed89065ba942447efdacc"));
        assert_eq!(parsed["binaries"]["mpd-eq"].as_str(), Some("55da6c03c4907261815ed40046a195be5e847e9a068bcdc6ff97d6443b0bac74"));
        assert_eq!(parsed["binaries"]["camilladsp"].as_str(), Some("820dc36491dfffb6ccf02afe1b804add6968095bf5e649918c5d523fdabfeb85"));
        for name in ["lib/homologation-eq/libadplug-2.3.3.so.0", "lib/homologation-eq/libbinio.so.1", "lib/homologation-eq/libcurl.so.4", "lib/libshine.so.3"] {
            assert!(parsed["resources"]["mpd-eq"][name].as_str().is_some(), "missing {name}");
        }
        assert!(!trusted_manifests().unwrap().contains(&HOMOLOGATION_MANIFEST));
    }

    #[cfg(all(feature = "homologation-package", target_arch = "aarch64"))]
    #[test]
    fn arm_homologation_manifest_is_the_pinned_pipewire_repair_and_keeps_the_new_eq() {
        assert_eq!(sha256(HOMOLOGATION_MANIFEST), HOMOLOGATION_MANIFEST_SHA256);
        let candidate: serde_json::Value = serde_json::from_slice(HOMOLOGATION_MANIFEST).unwrap();
        let installed: serde_json::Value = serde_json::from_slice(MANIFEST).unwrap();
        assert_eq!(manifest_machine(&candidate).unwrap(), 183);
        assert_ne!(candidate["binaries"]["mpd-eq"], installed["binaries"]["mpd-eq"]);
        let eq = crate::mpd_engine::MpdEngine::startup_fixture(
            PathBuf::from("/unused/mpd-eq"), Some(candidate["binaries"]["mpd-eq"].as_str().unwrap().into()),
        );
        assert!(eq.supports_coordinated_eq());
        assert!(!trusted_manifests().unwrap().contains(&HOMOLOGATION_MANIFEST));
    }

    // AUDIO-RELIABILITY-03: the v1 ARM64 bundle shipped a private libpipewire 0.3.65 that MPD
    // loaded through DT_RPATH ahead of the system library, which broke the system ALSA
    // PipeWire plugin and with it Shared playback. These invariants run on every architecture.
    #[test]
    fn arm64_homologation_runtime_never_hands_mpd_a_private_pipewire_client() {
        let text = include_str!("../../packaging/aarch64-homologation-runtimes.json");
        let manifest: serde_json::Value = serde_json::from_str(text).unwrap();
        for engine in ["mpd-direct", "mpd-eq"] {
            let resources = manifest["resources"][engine].as_object().unwrap();
            assert!(
                !resources.keys().any(|name| name.ends_with("libpipewire-0.3.so.0")),
                "{engine} must resolve the system libpipewire"
            );
        }
        // The isolated client remains CamillaDSP's, selected only by its scoped environment.
        let camilla = manifest["resources"]["camilladsp"].as_object().unwrap();
        assert!(camilla.contains_key("lib/camilla/libpipewire-0.3.so.0"));
        assert!(!camilla.contains_key("lib/libpipewire-0.3.so.0"));
        assert!(!text.contains("/home/"), "no absolute build path in the prepared manifest");
        // The previous manifest stays pinned as the input of the published 0.8.x derivations.
        let v1 = include_bytes!("../../packaging/aarch64-homologation-runtimes.v1.json");
        assert_eq!(sha256(v1), "d8d4df76ce0ffb5febbfc98cf286622394c52bf3228561005def688e32b23739");
        assert_eq!(
            manifest["build_provenance"]["pipewire_runtime_fix"]["input_manifest_sha256"].as_str(),
            Some(sha256(v1).as_str())
        );
        let v1: serde_json::Value = serde_json::from_slice(v1).unwrap();
        assert!(v1["resources"]["mpd-direct"].get("lib/libpipewire-0.3.so.0").is_some());
        // The only identities that may differ from v1 are search-path relocations and the removal.
        assert_eq!(manifest["binaries"]["mpd-eq"], v1["binaries"]["mpd-eq"], "mpd-eq code and search path are unchanged");
    }

    #[cfg(feature = "homologation-package")]
    #[test]
    fn homologation_runtime_root_verifies_all_three_engines() {
        assert_eq!(resolve_homologation(Kind::Direct).unwrap().file_name().unwrap(), "mpd-direct");
        assert_eq!(resolve_homologation(Kind::Eq).unwrap().file_name().unwrap(), "mpd-eq");
        assert_eq!(resolve_homologation(Kind::Camilla).unwrap().file_name().unwrap(), "camilladsp");
    }
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn sha256(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn current_target() -> &'static str {
        if cfg!(target_arch = "aarch64") { "aarch64-unknown-linux-gnu" }
        else { "x86_64-unknown-linux-gnu" }
    }

    fn current_machine() -> u16 {
        if cfg!(target_arch = "aarch64") { 183 } else { 62 }
    }

    fn other_target() -> &'static str {
        if cfg!(target_arch = "aarch64") { "x86_64-unknown-linux-gnu" }
        else { "aarch64-unknown-linux-gnu" }
    }

    fn other_machine() -> u16 {
        if cfg!(target_arch = "aarch64") { 62 } else { 183 }
    }

    fn fixture_elf(machine: u16, payload: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0u8; 64];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 2; // ELF64
        bytes[5] = 1; // little endian
        bytes[6] = 1; // current ELF version
        bytes[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        bytes[18..20].copy_from_slice(&machine.to_le_bytes());
        bytes[20..24].copy_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(payload);
        bytes
    }

    fn test_manifest_for_target(target: &str, binary: &[u8], resources: &[(&str, &[u8])]) -> Vec<u8> {
        let resources = resources
            .iter()
            .map(|(path, contents)| ((*path).to_owned(), serde_json::json!(sha256(contents))))
            .collect::<serde_json::Map<_, _>>();
        let architecture = target.split('-').next().unwrap();
        serde_json::json!({
            "schema": 2,
            "target": target,
            "architecture": architecture,
            "install_root": ROOT,
            "binaries": { "mpd-direct": sha256(binary) },
            "resources": { "mpd-direct": resources },
        })
        .to_string()
        .into_bytes()
    }

    fn test_manifest(binary: &[u8], resources: &[(&str, &[u8])]) -> Vec<u8> {
        test_manifest_for_target(current_target(), binary, resources)
    }

    fn write_test_runtime(
        root: &Path,
        manifest: &[u8],
        binary: &[u8],
        resources: &[(&str, &[u8], u32)],
    ) {
        fs::create_dir_all(root.join("lib")).unwrap();
        // Test fixtures must stay secure under hosts whose umask is 0002.
        fs::set_permissions(root, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(root.join("lib"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(root.join("manifest.json"), manifest).unwrap();
        fs::set_permissions(
            root.join("manifest.json"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        fs::write(root.join("mpd-direct"), binary).unwrap();
        fs::set_permissions(root.join("mpd-direct"), fs::Permissions::from_mode(0o755)).unwrap();
        for (path, contents, mode) in resources {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let mut directory = file.parent().unwrap();
            loop {
                if !directory.starts_with(root) { break; }
                fs::set_permissions(directory, fs::Permissions::from_mode(0o755)).unwrap();
                if directory == root { break; }
                directory = directory.parent().unwrap();
            }
            fs::write(&file, contents).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(*mode)).unwrap();
        }
    }

    #[cfg(all(debug_assertions, target_arch = "x86_64"))]
    #[test]
    fn development_allowlist_contains_hash_pinned_arch_and_fedora_profiles() {
        assert_eq!(sha256(ARCH_DEV_MANIFEST), ARCH_DEV_MANIFEST_SHA256);
        assert_eq!(
            sha256(ARCH_TARGET_DEV_MANIFEST),
            ARCH_TARGET_DEV_MANIFEST_SHA256
        );
        assert_eq!(sha256(FEDORA_DEV_MANIFEST), FEDORA_DEV_MANIFEST_SHA256);

        const APPROVED_MPD_DIRECT_SHA256: &str =
            "63b9906909ee2781860c2f8acbe29b527351a28d22bed89065ba942447efdacc";
        for manifest in [
            MANIFEST,
            ARCH_DEV_MANIFEST,
            ARCH_TARGET_DEV_MANIFEST,
            FEDORA_DEV_MANIFEST,
        ] {
            let parsed: serde_json::Value = serde_json::from_slice(manifest).unwrap();
            assert_eq!(
                parsed["binaries"]["mpd-direct"].as_str(),
                Some(APPROVED_MPD_DIRECT_SHA256),
                "every development profile must pin the homologated DoP-corrected MPD Direct"
            );
        }

        let allowed = trusted_manifests().unwrap();
        assert!(allowed.contains(&MANIFEST));
        assert!(allowed.contains(&ARCH_DEV_MANIFEST));
        assert!(allowed.contains(&ARCH_TARGET_DEV_MANIFEST));
        assert!(allowed.contains(&FEDORA_DEV_MANIFEST));
        assert_ne!(ARCH_DEV_MANIFEST, FEDORA_DEV_MANIFEST);
        assert_ne!(ARCH_TARGET_DEV_MANIFEST, FEDORA_DEV_MANIFEST);

        let historical_manifests = [
            include_bytes!(
                "../../packaging/qualified-0.5.4/historical/ubuntu-arch.runtime.json"
            )
            .as_slice(),
            include_bytes!("../../packaging/qualified-0.5.4/historical/fedora.runtime.json")
                .as_slice(),
        ];
        for manifest in historical_manifests {
            let parsed: serde_json::Value = serde_json::from_slice(manifest).unwrap();
            assert_eq!(
                parsed["binaries"]["mpd-direct"].as_str(),
                Some("7bf2a6c96fad672ee6a056335c1b8054a71107975c637b76f549751b43d0d4b1")
            );
            assert!(
                !allowed.contains(&manifest),
                "historical MPD Direct identities stay excluded"
            );
        }

        let mut altered_arch_manifest = ARCH_DEV_MANIFEST.to_vec();
        altered_arch_manifest.push(b' ');
        assert!(!allowed.contains(&altered_arch_manifest.as_slice()));

        let mut altered_arch_target_manifest = ARCH_TARGET_DEV_MANIFEST.to_vec();
        altered_arch_target_manifest.push(b' ');
        assert!(!allowed.contains(&altered_arch_target_manifest.as_slice()));

        let unknown_manifest = b"{\"schema\":999}";
        assert!(!allowed.contains(&unknown_manifest.as_slice()));
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn release_allowlist_contains_only_the_selected_package_manifest() {
        assert_eq!(trusted_manifests().unwrap(), &[MANIFEST]);
    }

    #[test]
    fn accepts_exact_allowlisted_arch_like_profile_and_verifies_its_extra_resource() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("runtime");
        let binary = fixture_elf(current_machine(), b"qualified mpd");
        let normal_library = b"qualified codec";
        let nettle = b"qualified nettle";
        let debian = test_manifest(&binary, &[("lib/libcodec.so", normal_library)]);
        let arch = test_manifest(
            &binary,
            &[
                ("lib/libcodec.so", normal_library),
                ("lib/libnettle.so.8", nettle),
            ],
        );
        assert_ne!(debian, arch);
        write_test_runtime(
            &root,
            &arch,
            &binary,
            &[
                ("lib/libcodec.so", normal_library, 0o644),
                ("lib/libnettle.so.8", nettle, 0o644),
            ],
        );

        assert_eq!(
            verify_at_with_manifests(&root, Kind::Direct, unsafe { libc::getuid() }, &[&debian]),
            Err(UNTRUSTED.into()),
            "the default package profile must reject an unlisted Arch manifest"
        );
        assert_eq!(
            verify_at_with_manifests(
                &root,
                Kind::Direct,
                unsafe { libc::getuid() },
                &[&debian, &arch]
            )
            .unwrap(),
            root.join("mpd-direct"),
            "an exact qualified Arch profile is accepted and each listed resource is still hashed"
        );
    }

    #[test]
    fn rejects_hash_mismatch_missing_resource_unsafe_path_and_insecure_permissions() {
        let uid = unsafe { libc::getuid() };
        let binary = fixture_elf(current_machine(), b"qualified mpd");
        let good_library = b"qualified library";

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("tampered-hash");
        let manifest = test_manifest(&binary, &[("lib/libfixture.so", good_library)]);
        write_test_runtime(
            &root,
            &manifest,
            &binary,
            &[("lib/libfixture.so", b"tampered", 0o644)],
        );
        assert_eq!(
            verify_at_with_manifests(&root, Kind::Direct, uid, &[&manifest]),
            Err(UNTRUSTED.into())
        );

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("missing-resource");
        let manifest = test_manifest(&binary, &[("lib/libfixture.so", good_library)]);
        write_test_runtime(&root, &manifest, &binary, &[]);
        assert_eq!(
            verify_at_with_manifests(&root, Kind::Direct, uid, &[&manifest]),
            Err(MISSING.into())
        );

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("unsafe-path");
        let unsafe_manifest = serde_json::json!({
            "binaries": { "mpd-direct": sha256(&binary) },
            "resources": { "mpd-direct": { "../outside.so": sha256(good_library) } },
        })
        .to_string()
        .into_bytes();
        write_test_runtime(&root, &unsafe_manifest, &binary, &[]);
        assert_eq!(
            verify_at_with_manifests(&root, Kind::Direct, uid, &[&unsafe_manifest]),
            Err(UNTRUSTED.into())
        );

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("unsafe-permissions");
        let manifest = test_manifest(&binary, &[("lib/libfixture.so", good_library)]);
        write_test_runtime(
            &root,
            &manifest,
            &binary,
            &[("lib/libfixture.so", good_library, 0o666)],
        );
        assert_eq!(
            verify_at_with_manifests(&root, Kind::Direct, uid, &[&manifest]),
            Err(UNTRUSTED.into())
        );
    }

    #[cfg(all(debug_assertions, target_arch = "aarch64"))]
    #[test]
    fn aarch64_development_allowlist_trusts_only_its_embedded_manifest() {
        assert_eq!(trusted_manifests().unwrap(), &[MANIFEST]);
        let parsed: serde_json::Value = serde_json::from_slice(MANIFEST).unwrap();
        assert_eq!(parsed["target"], "aarch64-unknown-linux-gnu");
        assert_eq!(parsed["architecture"], "aarch64");
    }

    #[test]
    fn selected_manifest_matches_compiled_architecture() {
        let parsed: serde_json::Value = serde_json::from_slice(MANIFEST).unwrap();
        assert_eq!(parsed["target"], current_target());
        assert_eq!(manifest_machine(&parsed).unwrap(), current_machine());
    }

    #[test]
    fn rejects_incompatible_manifest_and_executable_architectures() {
        let uid = unsafe { libc::getuid() };
        let good_binary = fixture_elf(current_machine(), b"good");
        let foreign_manifest = test_manifest_for_target(other_target(), &good_binary, &[]);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("foreign-manifest");
        write_test_runtime(&root, &foreign_manifest, &good_binary, &[]);
        assert_eq!(
            verify_at_with_manifests(&root, Kind::Direct, uid, &[&foreign_manifest]),
            Err(UNTRUSTED.into()),
            "a manifest for another target is rejected even if explicitly passed as a candidate"
        );

        let foreign_binary = fixture_elf(other_machine(), b"foreign");
        let manifest = test_manifest(&foreign_binary, &[]);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("foreign-executable");
        write_test_runtime(&root, &manifest, &foreign_binary, &[]);
        assert_eq!(
            verify_at_with_manifests(&root, Kind::Direct, uid, &[&manifest]),
            Err(UNTRUSTED.into()),
            "the actual ELF machine is checked independently of the pinned manifest hash"
        );
    }

    #[test]
    fn rejects_altered_executable_hash_with_matching_architecture() {
        let uid = unsafe { libc::getuid() };
        let approved = fixture_elf(current_machine(), b"approved");
        let changed = fixture_elf(current_machine(), b"altered");
        let manifest = test_manifest(&approved, &[]);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("altered-executable");
        write_test_runtime(&root, &manifest, &changed, &[]);
        assert_eq!(
            verify_at_with_manifests(&root, Kind::Direct, uid, &[&manifest]),
            Err(UNTRUSTED.into())
        );
    }

    #[test]
    fn pinned_manifest_and_fixed_location() {
        let m:serde_json::Value=serde_json::from_slice(MANIFEST).unwrap();
        assert_eq!(m["schema"],2); assert_eq!(m["install_root"],ROOT);
        assert_eq!(m["binaries"].as_object().unwrap().len(),3);
        for k in [Kind::Direct,Kind::Eq,Kind::Camilla] { assert_eq!(m["binaries"][k.name()].as_str().unwrap().len(),64); }
    }

    #[test]
    fn experimental_root_is_explicit_and_default_resolution_is_unchanged() {
        let root = PathBuf::from("/usr/lib");
        assert_eq!(configured_root(false, None).unwrap(), PathBuf::from(ROOT));
        if validate_root_ancestry(&root, 0).is_ok() {
            assert_eq!(
                configured_root(true, Some(root.clone().into_os_string())).unwrap(),
                root
            );
        } else {
            assert_eq!(
                configured_root(true, Some(root.clone().into_os_string())).unwrap_err(),
                UNTRUSTED
            );
        }
        assert_eq!(configured_root(true, None).unwrap_err(), MISSING);
        assert_eq!(
            configured_root(true, Some("relative-runtime".into())).unwrap_err(),
            UNTRUSTED
        );
    }

    #[cfg(all(debug_assertions, target_os = "linux"))]
    #[test]
    fn development_root_requires_secure_user_owned_tree_and_verifies_bundle_resources() {
        let uid = unsafe { libc::geteuid() };
        let home = std::env::var_os("HOME").expect("test HOME is set");
        let temp = tempfile::Builder::new().prefix("sonante-dev-runtime-").tempdir_in(home).unwrap();
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let root = temp.path().join("runtime");
        let binary = fixture_elf(current_machine(), b"qualified dev mpd");
        let library = b"qualified dev library";
        let manifest = test_manifest(&binary, &[("lib/libfixture.so", library)]);
        write_test_runtime(
            &root,
            &manifest,
            &binary,
            &[("lib/libfixture.so", library, 0o644)],
        );

        validate_development_root_ancestry(&root, uid)
            .expect("development runtime ancestry is secure");
        assert_eq!(
            verify_at_with_manifests(&root, Kind::Direct, uid, &[manifest.as_slice()]).unwrap(),
            root.join("mpd-direct")
        );
        fs::write(root.join("lib/libfixture.so"), b"changed library").unwrap();
        assert_eq!(
            verify_development_root_with_manifests(
                &root,
                Kind::Direct,
                uid,
                &[manifest.as_slice()],
            )
            .unwrap_err(),
            UNTRUSTED
        );
    }
    #[test]
    fn rejects_missing_altered_symlink_nonexec_writable_and_wrong_owner() {
        let root=std::env::temp_dir().join(format!("sonante-installed-{}",std::process::id()));
        fs::create_dir(&root).unwrap(); let uid=unsafe {libc::getuid()};
        let manifest=root.join("manifest.json"); let binary=root.join("mpd-direct");
        assert_eq!(verify_at(&root,Kind::Direct,uid).unwrap_err(),MISSING);
        fs::write(&manifest,MANIFEST).unwrap(); fs::set_permissions(&manifest,fs::Permissions::from_mode(0o644)).unwrap();
        fs::write(&binary,b"altered").unwrap(); fs::set_permissions(&binary,fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(verify_at(&root,Kind::Direct,uid).unwrap_err(),UNTRUSTED);
        assert!(open(&binary,uid.wrapping_add(1),true).is_err());
        for mode in [0o644,0o777,0o4755,0o2755] { fs::set_permissions(&binary,fs::Permissions::from_mode(mode)).unwrap(); assert!(open(&binary,uid,true).is_err()); }
        fs::remove_file(&binary).unwrap(); symlink(&manifest,&binary).unwrap(); assert!(open(&binary,uid,true).is_err());
        fs::write(&manifest,b"{}").unwrap(); assert_eq!(verify_at(&root,Kind::Direct,uid).unwrap_err(),UNTRUSTED);
        fs::remove_dir_all(root).unwrap();
    }
}
