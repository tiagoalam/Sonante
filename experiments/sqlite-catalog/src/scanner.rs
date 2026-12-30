//! Filesystem scanner backends.
//!
//! Catalog logic consumes a complete `WalkResult`; platform-specific path
//! traversal stays behind this module so it cannot silently weaken catalog
//! transaction semantics.

#[cfg(target_os = "linux")]
mod platform {
    use super::super::{is_audio, is_cue, is_sacd_candidate, DiskFile, Result, WalkResult};
    use std::{
        ffi::{c_char, c_void, CString, OsStr, OsString},
        fs::{self, File, OpenOptions},
        io::{BufReader, Read, Write},
        os::{
            fd::{AsRawFd, FromRawFd},
            raw::c_long,
            unix::{
                ffi::OsStrExt,
                fs::{MetadataExt, OpenOptionsExt},
            },
        },
        path::{Component, Path, PathBuf},
        sync::atomic::{AtomicBool, AtomicU64, Ordering},
    };

    static NEXT_REPLACEMENT_ID: AtomicU64 = AtomicU64::new(0);
    static LOGGED_KIO_FUSE_CTIME_BASELINE: AtomicBool = AtomicBool::new(false);

    const AT_FDCWD: i32 = -100;
    const O_CLOEXEC: i32 = 0x80000;
    const O_PATH: i32 = 0x200000;
    const O_RDONLY: i32 = 0;
    const O_RDWR: i32 = 0x0002;
    const O_CREAT: i32 = 0x0040;
    const O_EXCL: i32 = 0x0080;
    const EEXIST: i32 = 17;
    pub(super) const CIFS_SUPER_MAGIC: u32 = 0xFF53_4D42;
    pub(super) const FUSE_SUPER_MAGIC: u32 = 0x6573_5546;
    pub(super) const NFS_SUPER_MAGIC: u32 = 0x0000_6969;
    const AT_SYMLINK_NOFOLLOW: i32 = 0x0100;
    const AT_EMPTY_PATH: i32 = 0x1000;
    const AT_STATX_FORCE_SYNC: i32 = 0x2000;
    const STATX_BASIC_STATS: u32 = 0x0000_07ff;
    const STATX_REQUIRED_IDENTITY: u32 =
        0x0000_0001 | 0x0000_0002 | 0x0000_0040 | 0x0000_0080 | 0x0000_0100 | 0x0000_0200;
    const S_IFMT: u16 = 0o170000;
    const S_IFREG: u16 = 0o100000;
    const S_IFLNK: u16 = 0o120000;

    #[repr(C)]
    #[derive(Default)]
    struct StatxTimestamp {
        seconds: i64,
        nanoseconds: u32,
        reserved: i32,
    }

    // Keep this in sync with Linux's 256-byte struct statx. In particular,
    // the reserved tail lets older kernels safely write the current ABI.
    #[repr(C)]
    #[derive(Default)]
    pub(super) struct LinuxStatx {
        mask: u32,
        block_size: u32,
        attributes: u64,
        links: u32,
        uid: u32,
        gid: u32,
        mode: u16,
        spare0: u16,
        inode: u64,
        size: u64,
        blocks: u64,
        attributes_mask: u64,
        access_time: StatxTimestamp,
        birth_time: StatxTimestamp,
        change_time: StatxTimestamp,
        modification_time: StatxTimestamp,
        special_device_major: u32,
        special_device_minor: u32,
        device_major: u32,
        device_minor: u32,
        mount_id: u64,
        direct_io_memory_alignment: u32,
        direct_io_offset_alignment: u32,
        subvolume: u64,
        atomic_write_unit_min: u32,
        atomic_write_unit_max: u32,
        atomic_write_segments_max: u32,
        direct_io_read_offset_alignment: u32,
        atomic_write_unit_max_opt: u32,
        spare2: u32,
        spare3: [u64; 8],
    }

    unsafe extern "C" {
        fn openat(dirfd: i32, pathname: *const c_char, flags: i32, ...) -> i32;
        fn renameat(
            old_dirfd: i32,
            old_path: *const c_char,
            new_dirfd: i32,
            new_path: *const c_char,
        ) -> i32;
        fn unlinkat(dirfd: i32, pathname: *const c_char, flags: i32) -> i32;
        fn getrandom(buffer: *mut u8, length: usize, flags: u32) -> isize;
        fn fstatfs(fd: i32, buffer: *mut c_void) -> i32;
        fn statx(
            dirfd: i32,
            pathname: *const c_char,
            flags: i32,
            mask: u32,
            buffer: *mut LinuxStatx,
        ) -> i32;
    }

    fn c_name(name: &OsStr) -> Result<CString> {
        CString::new(name.as_bytes()).map_err(|_| "directory entry contains NUL byte".into())
    }

    fn descriptor_path(file: &File) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
    }

    fn open_root(root: &Path) -> Result<File> {
        if !crate::mounts::admit(root) { return Err("source root is not mounted".into()); }
        let name = c_name(root.as_os_str())?;
        // O_NOFOLLOW prevents a final-component substitution. Comparing the
        // opened descriptor's procfs target with the canonical root also
        // detects a redirected ancestor between canonicalization and open.
        let fd = unsafe {
            openat(
                AT_FDCWD,
                name.as_ptr(),
                O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW | O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(format!(
                "cannot securely open source root: {}",
                std::io::Error::last_os_error()
            ));
        }
        let file = unsafe { File::from_raw_fd(fd) };
        let actual = fs::canonicalize(descriptor_path(&file))
            .map_err(|e| format!("cannot verify opened source root: {e}"))?;
        if actual != root {
            return Err("source root changed while opening; explicit repair required".into());
        }
        Ok(file)
    }

    fn index_source_identity(file: &File) -> Result<String> {
        const STATX_MNT_ID_UNIQUE: u32 = 0x4000;
        let fd = file.as_raw_fd();
        let metadata = file.metadata().map_err(|_| "SQLITE_WIZARD_SOURCE_UNAVAILABLE")?;
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")
            .map_err(|_| "SQLITE_WIZARD_SOURCE_UNAVAILABLE")?;
        let mut identity = LinuxStatx::default();
        let stat = unsafe {
            statx(
                fd,
                c"".as_ptr(),
                AT_EMPTY_PATH | AT_STATX_FORCE_SYNC,
                STATX_MNT_ID_UNIQUE | libc::STATX_BTIME,
                &mut identity,
            )
        };
        let mount = if stat == 0 && identity.mask & STATX_MNT_ID_UNIQUE != 0 {
            format!("mount:{}", identity.mount_id)
        } else {
            // Old kernels only expose recyclable mount IDs. Restrict that
            // fallback to the process which captured the selection.
            let fdinfo = fs::read_to_string(format!("/proc/self/fdinfo/{fd}"))
                .map_err(|_| "SQLITE_WIZARD_SOURCE_UNAVAILABLE")?;
            let mount_id = fd_mount_id(&fdinfo).ok_or("SQLITE_WIZARD_SOURCE_UNAVAILABLE")?;
            let process = fs::read_to_string("/proc/self/stat")
                .map_err(|_| "SQLITE_WIZARD_SOURCE_UNAVAILABLE")?;
            let process_start = process
                .rsplit_once(')')
                .and_then(|(_, fields)| fields.split_ascii_whitespace().nth(19))
                .ok_or("SQLITE_WIZARD_SOURCE_UNAVAILABLE")?;
            format!("process:{}:{process_start}:{mount_id}", std::process::id())
        };
        let birth = if stat == 0 && identity.mask & libc::STATX_BTIME != 0 {
            format!("{}:{}", identity.birth_time.seconds, identity.birth_time.nanoseconds)
        } else {
            String::new()
        };
        Ok(format!("{}:{mount}:{}:{}:{birth}", boot.trim(), metadata.dev(), metadata.ino()))
    }

    pub(crate) fn capture_index_source_identity(root: &Path) -> Result<String> {
        let file = open_root(root).map_err(|_| "SQLITE_WIZARD_SOURCE_UNAVAILABLE")?;
        fs::read_dir(descriptor_path(&file)).map_err(|_| "SQLITE_WIZARD_SOURCE_UNAVAILABLE")?;
        index_source_identity(&file)
    }

    fn block_aliases(directory: &str, device: u64) -> Option<Vec<String>> {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let mut matches = Vec::new();
        for entry in fs::read_dir(directory).ok()? {
            let entry = entry.ok()?;
            let Ok(metadata) = fs::metadata(entry.path()) else { continue };
            if metadata.file_type().is_block_device() && metadata.rdev() == device {
                matches.push(entry.file_name().into_string().ok()?);
            }
        }
        matches.sort();
        Some(matches)
    }

    fn durable_block_key(device: u64) -> Option<String> {
        let uuids = block_aliases("/dev/disk/by-uuid", device)?;
        let [uuid] = uuids.as_slice() else { return None };
        if uuid.is_empty() || !uuid.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') {
            return None;
        }
        // Volume UUIDs alone can survive cloning to a different disk.
        let hardware = block_aliases("/dev/disk/by-id", device)?.into_iter().find(|id|
            ["wwn-", "nvme-eui.", "nvme-uuid.", "ata-", "usb-", "scsi-"]
                .iter().any(|prefix| id.starts_with(prefix)) && !id.contains('|'))?;
        Some(format!("{}:{hardware}", uuid.to_ascii_lowercase()))
    }

    fn trash_filesystem(mount_id: u64, mountinfo: &str) -> Result<&str> {
        let filesystem = mount_type_for_id(mount_id, mountinfo).ok_or("missing filesystem type")?;
        match filesystem {
            "cifs" | "smb3" | "nfs" | "nfs4" => Err("network_origin_unverified".into()),
            "ext4" | "btrfs" | "xfs" | "tmpfs" | "overlay" => Ok(filesystem),
            _ => Err("filesystem origin cannot be proven for cleanup".into()),
        }
    }

    #[cfg(test)]
    #[test]
    fn simulated_reconnected_network_mounts_remain_unverified() {
        for filesystem in ["cifs", "smb3", "nfs", "nfs4"] {
            let mounts = format!(
                "18 1 0:42 / /music rw - {filesystem} server:/music rw
                 31 1 0:63 / /music rw - {filesystem} server:/music rw
"
            );
            for mount_id in [18, 31] {
                assert_eq!(trash_filesystem(mount_id, &mounts).unwrap_err(), "network_origin_unverified");
            }
        }
    }

    /// Capture a current mount proof and, where supported, a durable volume identity.
    pub(crate) fn trash_origin(root: &Path) -> Result<String> {
        let file = open_root(root)?;
        let fd = file.as_raw_fd();
        let fdinfo = fs::read_to_string(format!("/proc/self/fdinfo/{fd}")).map_err(|e| e.to_string())?;
        let mount_id = fd_mount_id(&fdinfo).ok_or("missing mount ID")?;
        let mountinfo = fs::read_to_string("/proc/self/mountinfo").map_err(|e| e.to_string())?;
        // A local filesystem has no remote endpoint that can change behind
        // an otherwise unchanged Linux mount instance.
        let filesystem = trash_filesystem(mount_id, &mountinfo)?;
        let root_text = root.to_str().ok_or("source path cannot be compared to mountinfo")?;
        let escaped = root_text.replace('\\', "\\134").replace(' ', "\\040")
            .replace('\t', "\\011").replace('\n', "\\012");
        let prefix = format!("{}/", escaped.trim_end_matches('/'));
        if mountinfo.lines().any(|line| line.split_ascii_whitespace().nth(4)
            .is_some_and(|mountpoint| mountpoint.starts_with(&prefix))) {
            return Err("nested mounts prevent source cleanup".into());
        }
        fs::read_dir(descriptor_path(&file)).map_err(|e| e.to_string())?;
        let mut identity = LinuxStatx::default();
        const STATX_MNT_ID_UNIQUE: u32 = 0x4000;
        let result = unsafe {
            statx(fd, c"".as_ptr(), AT_EMPTY_PATH | libc::AT_STATX_FORCE_SYNC,
                STATX_MNT_ID_UNIQUE | libc::STATX_INO | libc::STATX_BTIME, &mut identity)
        };
        let required = STATX_MNT_ID_UNIQUE | libc::STATX_INO | libc::STATX_BTIME;
        if result != 0 || identity.mask & required != required {
            return Err("unique mount identity unavailable".into());
        }
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|e| e.to_string())?;
        let root_key = format!("{}:{}:{}", identity.inode,
            identity.birth_time.seconds, identity.birth_time.nanoseconds);
        let session = format!("{}:{}:{root_key}", boot.trim(), identity.mount_id);
        // Btrfs subvolumes can have a virtual dev_t. Until that mapping is
        // independently established, keep their existing session-only policy.
        let durable = if matches!(filesystem, "ext4" | "xfs") {
            use std::os::unix::fs::MetadataExt;
            let device = file.metadata().map_err(|error| error.to_string())?.dev();
            durable_block_key(device).map(|volume| format!("{filesystem}:{volume}:{root_key}"))
        } else { None };
        Ok(match durable {
            Some(durable) => format!("{session}|{durable}"),
            None => session,
        })
    }

    pub(crate) fn trash_file_absent(root: &Path, relative: &Path) -> Result<bool> {
        let Some((parent, leaf)) = open_parent_if_present(root, relative)? else { return Ok(true) };
        match open_child_if_present(&parent, &leaf)? {
            None => Ok(true),
            Some(file) => {
                if !file.metadata().map_err(|e| e.to_string())?.is_file() {
                    return Err("catalog path is no longer a regular file".into());
                }
                OpenOptions::new().read(true).custom_flags(O_CLOEXEC | libc::O_NONBLOCK)
                    .open(descriptor_path(&file)).map_err(|e| e.to_string())?;
                Ok(false)
            }
        }
    }

    fn open_child(parent: &File, name: &OsStr) -> Result<File> {
        let name = c_name(name)?;
        let fd = unsafe {
            openat(
                parent.as_raw_fd(),
                name.as_ptr(),
                O_PATH | libc::O_NOFOLLOW | O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(format!(
                "directory entry changed or became inaccessible: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    /// O_PATH descriptors are secure anchors for traversal, but Linux rejects
    /// fsync on them with EBADF. Reopen `.` through the anchored descriptor as
    /// a syncable directory handle, without resolving the source path again.
    fn open_syncable_directory(directory: &File) -> std::io::Result<File> {
        let dot = CString::new(".").expect("static directory component has no NUL");
        let fd = unsafe {
            openat(
                directory.as_raw_fd(),
                dot.as_ptr(),
                O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let syncable = unsafe { File::from_raw_fd(fd) };
        let anchored = directory.metadata()?;
        let opened = syncable.metadata()?;
        if !opened.is_dir() || anchored.dev() != opened.dev() || anchored.ino() != opened.ino() {
            return Err(std::io::Error::other("anchored directory identity changed"));
        }
        Ok(syncable)
    }

    fn mtime_ns(metadata: &fs::Metadata) -> Result<i64> {
        Ok(metadata
            .mtime()
            .saturating_mul(1_000_000_000)
            .saturating_add(metadata.mtime_nsec()))
    }

    type FileStamp = (u64, u64, i64, i64, i64);

    pub(super) fn stamp(metadata: &fs::Metadata) -> Result<FileStamp> {
        let ctime_ns = metadata
            .ctime()
            .saturating_mul(1_000_000_000)
            .saturating_add(metadata.ctime_nsec());
        Ok((
            metadata.dev(),
            metadata.ino(),
            i64::try_from(metadata.len()).unwrap_or(i64::MAX),
            mtime_ns(metadata)?,
            ctime_ns,
        ))
    }

    fn format_ns(value: i64) -> String {
        format!(
            "{}s+{}ns",
            value.div_euclid(1_000_000_000),
            value.rem_euclid(1_000_000_000)
        )
    }

    fn stamp_difference(
        expected: (u64, u64, i64, i64, i64),
        observed: (u64, u64, i64, i64, i64),
    ) -> String {
        let mut differences = Vec::new();
        if expected.0 != observed.0 {
            differences.push(format!("device={}→{}", expected.0, observed.0));
        }
        if expected.1 != observed.1 {
            differences.push(format!("inode={}→{}", expected.1, observed.1));
        }
        if expected.2 != observed.2 {
            differences.push(format!("size={}→{}", expected.2, observed.2));
        }
        if expected.3 != observed.3 {
            differences.push(format!(
                "mtime={}→{}",
                format_ns(expected.3),
                format_ns(observed.3)
            ));
        }
        if expected.4 != observed.4 {
            differences.push(format!(
                "ctime={}→{}",
                format_ns(expected.4),
                format_ns(observed.4)
            ));
        }
        if differences.is_empty() {
            "none".to_owned()
        } else {
            differences.join(",")
        }
    }

    pub(super) fn stamp_mismatch(phase: &str, expected: FileStamp, observed: FileStamp) -> String {
        format!("{phase}[{}]", stamp_difference(expected, observed))
    }

    fn same_except_ctime(left: FileStamp, right: FileStamp) -> bool {
        left.0 == right.0 && left.1 == right.1 && left.2 == right.2 && left.3 == right.3
    }

    pub(super) fn resolve_kio_fuse_enumerated_stamp(
        expected: FileStamp,
        observed: FileStamp,
    ) -> Result<FileStamp> {
        if expected == observed || same_except_ctime(expected, observed) {
            return Ok(observed);
        }
        Err(format!(
            "audio file changed after filesystem enumeration (KIO FUSE): {}; ctime_only_rebaseline_refused",
            stamp_mismatch("path_handle_fstat", expected, observed)
        ))
    }

    /// NFS reports an anonymous `st_dev` that can differ between mounts or
    /// automounter instances even though the server file is the same object.
    /// The device is therefore not part of the identity here: inode, size,
    /// mtime and ctime must all still match the enumerated values. The
    /// observed stamp becomes the baseline for the rest of the extraction.
    pub(super) fn resolve_nfs_enumerated_stamp(
        expected: FileStamp,
        observed: FileStamp,
    ) -> Result<FileStamp> {
        if expected.1 == observed.1
            && expected.2 == observed.2
            && expected.3 == observed.3
            && expected.4 == observed.4
        {
            return Ok(observed);
        }
        Err(format!(
            "audio file changed after filesystem enumeration (NFS): {}; device_only_difference_not_present",
            stamp_mismatch("path_handle_fstat", expected, observed)
        ))
    }

    pub(super) fn stamp_matches_after_extraction(expected: FileStamp, observed: FileStamp) -> bool {
        expected == observed
    }

    // Linux CIFS maps SMB ChangeTime to st_ctime and LastWriteTime to
    // st_mtime. ChangeTime can advance for metadata changes without a data
    // stream write; accept it only after force-sync confirms every other
    // identity field and a second force-sync confirms the new ctime is stable.
    fn cifs_ctime_drift_candidate(
        expected: FileStamp,
        initial: FileStamp,
        refreshed: FileStamp,
    ) -> bool {
        (initial == expected || same_except_ctime(expected, initial))
            && same_except_ctime(expected, refreshed)
            && refreshed.4 != expected.4
    }

    pub(super) fn filesystem_magic(file: &File) -> std::io::Result<u32> {
        // f_type is the first long in struct statfs. Use a generously sized,
        // naturally aligned buffer so the kernel's architecture-specific
        // struct can be written without adding a platform crate dependency.
        let mut words = [0 as c_long; 32];
        let result = unsafe { fstatfs(file.as_raw_fd(), words.as_mut_ptr().cast()) };
        if result != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(words[0] as u32)
    }

    pub(super) fn fd_mount_id(fdinfo: &str) -> Option<u64> {
        fdinfo
            .lines()
            .find_map(|line| line.strip_prefix("mnt_id:")?.trim().parse().ok())
    }

    pub(super) fn mount_type_for_id(mount_id: u64, mountinfo: &str) -> Option<&str> {
        mountinfo.lines().find_map(|line| {
            let (mount_fields, filesystem_fields) = line.split_once(" - ")?;
            let listed_id = mount_fields
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()?;
            if listed_id != mount_id {
                return None;
            }
            filesystem_fields.split_whitespace().next()
        })
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    pub(super) enum FileSystemIdentity {
        Cifs,
        KioFuse,
        Nfs,
        Other { magic: u32, detail: String },
    }

    pub(super) fn filesystem_identity(file: &File) -> FileSystemIdentity {
        let magic = match filesystem_magic(file) {
            Ok(magic) => magic,
            Err(error) => {
                return FileSystemIdentity::Other {
                    magic: 0,
                    detail: format!("filesystem_magic_detection_error={error}"),
                };
            }
        };
        if magic == CIFS_SUPER_MAGIC {
            return FileSystemIdentity::Cifs;
        }
        if magic == NFS_SUPER_MAGIC {
            return FileSystemIdentity::Nfs;
        }
        if magic != FUSE_SUPER_MAGIC {
            return FileSystemIdentity::Other {
                magic,
                detail: "mount_type=not_fuse".to_owned(),
            };
        }

        let fdinfo_path = format!("/proc/self/fdinfo/{}", file.as_raw_fd());
        let mount_id = fs::read_to_string(&fdinfo_path)
            .map_err(|error| format!("cannot_read_fdinfo={error}"))
            .and_then(|contents| {
                fd_mount_id(&contents).ok_or_else(|| "fdinfo_mnt_id_missing".to_owned())
            });
        let mount_type = mount_id.and_then(|mount_id| {
            fs::read_to_string("/proc/self/mountinfo")
                .map_err(|error| format!("cannot_read_mountinfo={error}"))
                .map(|contents| {
                    mount_type_for_id(mount_id, &contents)
                        .map(str::to_owned)
                        .ok_or_else(|| format!("mount_id={mount_id}_not_found_in_mountinfo"))
                })?
        });
        match mount_type {
            Ok(mount_type) if mount_type == "fuse.kio-fuse" => FileSystemIdentity::KioFuse,
            Ok(mount_type) => FileSystemIdentity::Other {
                magic,
                detail: format!("mount_type={mount_type}"),
            },
            Err(error) => FileSystemIdentity::Other {
                magic,
                detail: format!("mount_type_detection_error={error}"),
            },
        }
    }

    fn filesystem_description(identity: &FileSystemIdentity) -> String {
        match identity {
            FileSystemIdentity::Cifs => "filesystem_type=cifs".to_owned(),
            FileSystemIdentity::KioFuse => "filesystem_type=fuse.kio-fuse".to_owned(),
            FileSystemIdentity::Nfs => "filesystem_type=nfs".to_owned(),
            FileSystemIdentity::Other { magic, detail } => {
                format!("filesystem_magic=0x{magic:08x}; {detail}")
            }
        }
    }

    pub(super) fn catalog_stamp(file: &File, metadata: &fs::Metadata) -> Result<FileStamp> {
        let mut observed = stamp(metadata)?;
        // KIO FUSE explicitly reports no ctime/btime support and seeds ctime
        // from CLOCK_REALTIME for each UDS refresh. Persisting that synthetic
        // clock value in SQLite would make an unchanged remote file look new
        // on every later enumeration. Zero means "not supplied by this view";
        // with_open_file still binds extraction to a fresh pre-parse baseline
        // and checks every other identity/content attribute before and after.
        if filesystem_identity(file) == FileSystemIdentity::KioFuse {
            observed.4 = 0;
        }
        Ok(observed)
    }

    fn linux_device_number(major: u32, minor: u32) -> u64 {
        let major = u64::from(major);
        let minor = u64::from(minor);
        (minor & 0xff)
            | ((major & 0x0fff) << 8)
            | ((minor & 0xffff_ff00) << 12)
            | ((major & 0xffff_f000) << 32)
    }

    fn force_sync_statx(dirfd: i32, pathname: *const c_char, flags: i32) -> Result<LinuxStatx> {
        let mut observed = LinuxStatx::default();
        let result = unsafe {
            statx(
                dirfd,
                pathname,
                flags | AT_STATX_FORCE_SYNC,
                STATX_BASIC_STATS,
                &mut observed,
            )
        };
        if result != 0 {
            return Err(format!(
                "cannot force-refresh CIFS file attributes with statx: {}",
                std::io::Error::last_os_error()
            ));
        }
        if observed.mask & STATX_REQUIRED_IDENTITY != STATX_REQUIRED_IDENTITY {
            return Err(format!(
                "CIFS statx force-refresh omitted required identity attributes (mask=0x{:x})",
                observed.mask
            ));
        }
        Ok(observed)
    }

    fn stamp_from_statx(observed: &LinuxStatx) -> FileStamp {
        let timestamp_ns = |timestamp: &StatxTimestamp| {
            timestamp
                .seconds
                .saturating_mul(1_000_000_000)
                .saturating_add(i64::from(timestamp.nanoseconds))
        };
        (
            linux_device_number(observed.device_major, observed.device_minor),
            observed.inode,
            i64::try_from(observed.size).unwrap_or(i64::MAX),
            timestamp_ns(&observed.modification_time),
            timestamp_ns(&observed.change_time),
        )
    }

    pub(super) fn force_sync_stamp(file: &File) -> Result<FileStamp> {
        let empty_path = CString::new("").expect("empty path has no NUL");
        let observed = force_sync_statx(file.as_raw_fd(), empty_path.as_ptr(), AT_EMPTY_PATH)?;
        if observed.mode & S_IFMT != S_IFREG {
            return Err("audio entry is no longer a regular file after CIFS force-refresh".into());
        }
        Ok(stamp_from_statx(&observed))
    }

    pub(super) fn force_sync_named_entry(
        parent: &File,
        leaf: &OsStr,
    ) -> Result<(FileStamp, bool, bool)> {
        let leaf = c_name(leaf)?;
        let observed = force_sync_statx(parent.as_raw_fd(), leaf.as_ptr(), AT_SYMLINK_NOFOLLOW)?;
        Ok((
            stamp_from_statx(&observed),
            observed.mode & S_IFMT == S_IFREG,
            observed.mode & S_IFMT == S_IFLNK,
        ))
    }

    pub(super) fn resolve_cifs_enumerated_stamp(
        expected: FileStamp,
        initial: FileStamp,
        refreshed_once: FileStamp,
        refreshed_twice: FileStamp,
    ) -> Result<FileStamp> {
        // A forced sync that returns the enumeration stamp keeps the original
        // baseline. Only a stable ctime-only refresh may replace it.
        if refreshed_once == expected && refreshed_twice == expected {
            return Ok(expected);
        }
        if cifs_ctime_drift_candidate(expected, initial, refreshed_once)
            && refreshed_once == refreshed_twice
        {
            return Ok(refreshed_once);
        }
        Err(format!(
            "audio file changed after filesystem enumeration (CIFS force-sync): {}; {}; {}; {}",
            stamp_mismatch("path_handle_fstat", expected, initial),
            stamp_mismatch("path_handle_statx_force_sync_1", expected, refreshed_once),
            stamp_mismatch("path_handle_statx_force_sync_2", expected, refreshed_twice),
            if refreshed_once == refreshed_twice {
                "force_sync_stability=stable"
            } else {
                "force_sync_stability=changed_between_observations"
            }
        ))
    }

    fn log_identity_diagnostic(message: String) -> String {
        eprintln!("[sonante-sqlite-catalog] {message}");
        message
    }

    fn log_kio_fuse_ctime_baseline(
        relative: &Path,
        previous: FileStamp,
        baseline: FileStamp,
        phase: &str,
    ) {
        if previous.4 != baseline.4 && !LOGGED_KIO_FUSE_CTIME_BASELINE.swap(true, Ordering::Relaxed)
        {
            eprintln!(
                "[sonante-sqlite-catalog] KIO FUSE synthetic ctime baseline refreshed before extraction (relative_path={} phase={}): {}; source=KIO FUSE default ctime; catalog_ctime_ns=0 baseline_ctime={}",
                relative.display(),
                phase,
                stamp_mismatch("pre_extraction_baseline", previous, baseline),
                format_ns(baseline.4)
            );
        }
    }

    fn resolve_enumerated_observations(
        expected: FileStamp,
        first: FileStamp,
        second: FileStamp,
    ) -> Result<FileStamp> {
        if first == expected || second == expected {
            return Ok(expected);
        }
        Err(format!(
            "audio file changed after filesystem enumeration: {}; {}",
            stamp_mismatch("path_handle_fstat_1", expected, first),
            stamp_mismatch("path_handle_fstat_2", expected, second)
        ))
    }

    #[cfg(test)]
    pub(super) fn verify_enumerated_stamp<F>(expected: FileStamp, mut observe: F) -> Result<()>
    where
        F: FnMut() -> Result<FileStamp>,
    {
        // The generic verifier rechecks a transient fstat mismatch once.
        // CIFS callers use statx force-sync before accepting a new ctime.
        let first = observe()?;
        if first == expected {
            return Ok(());
        }
        resolve_enumerated_observations(expected, first, observe()?).map(|_| ())
    }

    fn open_parent(root: &Path, relative: &Path) -> Result<(File, OsString)> {
        let components = relative
            .components()
            .map(|component| match component {
                Component::Normal(name) => Ok(name.to_os_string()),
                _ => Err("unsafe relative path for secure file open".to_owned()),
            })
            .collect::<Result<Vec<_>>>()?;
        let Some((leaf, parents)) = components.split_last() else {
            return Err("empty relative path for secure file open".into());
        };

        let mut parent = open_root(root)?;
        for name in parents {
            let child = open_child(&parent, name)?;
            let metadata = child
                .metadata()
                .map_err(|error| format!("cannot inspect parent directory: {error}"))?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err("directory path changed or contains a symlink".into());
            }
            parent = child;
        }
        Ok((parent, leaf.clone()))
    }

    fn open_child_if_present(parent: &File, name: &OsStr) -> Result<Option<File>> {
        let name = c_name(name)?;
        let fd = unsafe {
            openat(
                parent.as_raw_fd(),
                name.as_ptr(),
                O_PATH | libc::O_NOFOLLOW | O_CLOEXEC,
            )
        };
        if fd < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::NotFound {
                return Ok(None);
            }
            return Err(format!("cannot securely open cover entry: {error}"));
        }
        Ok(Some(unsafe { File::from_raw_fd(fd) }))
    }

    fn open_parent_if_present(root: &Path, relative: &Path) -> Result<Option<(File, OsString)>> {
        let components = relative
            .components()
            .map(|component| match component {
                Component::Normal(name) => Ok(name.to_os_string()),
                _ => Err("unsafe relative path for secure cover open".to_owned()),
            })
            .collect::<Result<Vec<_>>>()?;
        let Some((leaf, parents)) = components.split_last() else {
            return Err("empty relative path for secure cover open".into());
        };

        let mut parent = open_root(root)?;
        for name in parents {
            let Some(child) = open_child_if_present(&parent, name)? else {
                return Ok(None);
            };
            let metadata = child
                .metadata()
                .map_err(|error| format!("cannot inspect cover directory: {error}"))?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err("cover path changed or contains a symlink".into());
            }
            parent = child;
        }
        Ok(Some((parent, leaf.clone())))
    }

    /// Read a bounded regular file through descriptor-anchored directories.
    /// Missing candidates are ordinary; symlinks, special files, oversized
    /// files, and files changed while being read are rejected.
    pub(crate) fn read_relative_file(
        root: &Path,
        relative: &Path,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>> {
        let Some((parent, leaf)) = open_parent_if_present(root, relative)? else {
            return Ok(None);
        };
        let Some(path_handle) = open_child_if_present(&parent, &leaf)? else {
            return Ok(None);
        };
        let before = path_handle
            .metadata()
            .map_err(|error| format!("cannot inspect cover file: {error}"))?;
        if before.file_type().is_symlink() {
            return Err("cover entry is a symlink".into());
        }
        if !before.is_file() {
            return Err("cover entry is not a regular file".into());
        }
        if before.len() > max_bytes as u64 {
            return Err("cover file exceeds size limit".into());
        }
        let expected = stamp(&before)?;
        let mut readable = OpenOptions::new()
            .read(true)
            .custom_flags(O_CLOEXEC | 0x800)
            .open(descriptor_path(&path_handle))
            .map_err(|error| format!("cannot read validated cover file: {error}"))?;
        if stamp(
            &readable
                .metadata()
                .map_err(|error| format!("cannot inspect opened cover file: {error}"))?,
        )? != expected
        {
            return Err("cover file identity changed while opening".into());
        }

        let mut bytes = Vec::with_capacity(before.len().min(max_bytes as u64) as usize);
        Read::by_ref(&mut readable)
            .take(max_bytes as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("cannot read cover file: {error}"))?;
        if bytes.len() > max_bytes {
            return Err("cover file grew beyond size limit".into());
        }
        let opened_after = path_handle
            .metadata()
            .map_err(|error| format!("cannot recheck opened cover file: {error}"))?;
        let entry_after = open_child_if_present(&parent, &leaf)?
            .ok_or_else(|| "cover entry disappeared while being read".to_owned())?
            .metadata()
            .map_err(|error| format!("cannot recheck cover directory entry: {error}"))?;
        if stamp(&opened_after)? != expected
            || stamp(&entry_after)? != expected
            || entry_after.file_type().is_symlink()
            || !entry_after.is_file()
        {
            return Err("cover file changed during read".into());
        }
        Ok(Some(bytes))
    }

    /// Open a previously enumerated regular file relative to descriptor-anchored
    /// directories, parse it while the handle is alive, and reject the result if
    /// the opened object or its directory entry changed during the read.
    pub(crate) fn with_open_file<T, F>(root: &Path, expected: &DiskFile, parse: F) -> Result<T>
    where
        F: FnOnce(BufReader<File>) -> T,
    {
        let (parent, leaf) = open_parent(root, &expected.relative)?;
        let path_handle = open_child(&parent, &leaf)?;
        let before = path_handle
            .metadata()
            .map_err(|error| format!("cannot inspect audio file: {error}"))?;
        if before.file_type().is_symlink() || !before.is_file() {
            return Err("audio entry is no longer a regular file".into());
        }
        let expected_stamp = (
            expected.device,
            expected.inode,
            expected.size,
            expected.mtime_ns,
            expected.ctime_ns,
        );
        let first_metadata = path_handle
            .metadata()
            .map_err(|error| format!("cannot inspect audio file: {error}"))?;
        let first_stamp = stamp(&first_metadata)?;
        let filesystem = filesystem_identity(&path_handle);
        let kio_fuse = filesystem == FileSystemIdentity::KioFuse;
        let mut cifs_force_sync_used = false;
        let mut expected_stamp = if first_stamp == expected_stamp {
            expected_stamp
        } else {
            match &filesystem {
                FileSystemIdentity::Cifs => {
                    cifs_force_sync_used = true;
                    let refreshed_once = force_sync_stamp(&path_handle).map_err(|error| {
                        log_identity_diagnostic(format!(
                            "audio file changed after filesystem enumeration (relative_path={}): {}; statx_force_sync_1={error}",
                            expected.relative.display(),
                            stamp_mismatch("path_handle_fstat", expected_stamp, first_stamp)
                        ))
                    })?;
                    if refreshed_once == expected_stamp {
                        expected_stamp
                    } else if cifs_ctime_drift_candidate(
                        expected_stamp,
                        first_stamp,
                        refreshed_once,
                    ) {
                        let refreshed_twice = force_sync_stamp(&path_handle).map_err(|error| {
                            log_identity_diagnostic(format!(
                                "audio file changed after filesystem enumeration (relative_path={}): {}; {}; statx_force_sync_2={error}",
                                expected.relative.display(),
                                stamp_mismatch("path_handle_fstat", expected_stamp, first_stamp),
                                stamp_mismatch(
                                    "path_handle_statx_force_sync_1",
                                    expected_stamp,
                                    refreshed_once
                                )
                            ))
                        })?;
                        let baseline = resolve_cifs_enumerated_stamp(
                            expected_stamp,
                            first_stamp,
                            refreshed_once,
                            refreshed_twice,
                        )
                        .map_err(|error| {
                            log_identity_diagnostic(format!(
                                "{error} (relative_path={})",
                                expected.relative.display()
                            ))
                        })?;
                        if baseline.4 != expected_stamp.4 {
                            eprintln!(
                                "[sonante-sqlite-catalog] CIFS ctime baseline refreshed before metadata extraction (relative_path={}): device={} inode={} size={} mtime={} enumerated_ctime={} force_sync_ctime={}",
                                expected.relative.display(),
                                baseline.0,
                                baseline.1,
                                baseline.2,
                                format_ns(baseline.3),
                                format_ns(expected_stamp.4),
                                format_ns(baseline.4)
                            );
                        }
                        baseline
                    } else {
                        return Err(log_identity_diagnostic(format!(
                            "audio file changed after filesystem enumeration (relative_path={}): {}; {}; CIFS rebaseline_refused=non_ctime_identity_divergence",
                            expected.relative.display(),
                            stamp_mismatch("path_handle_fstat", expected_stamp, first_stamp),
                            stamp_mismatch(
                                "path_handle_statx_force_sync_1",
                                expected_stamp,
                                refreshed_once
                            )
                        )));
                    }
                }
                FileSystemIdentity::Nfs => {
                    resolve_nfs_enumerated_stamp(expected_stamp, first_stamp).map_err(|error| {
                        log_identity_diagnostic(format!(
                            "{error} (relative_path={}; {})",
                            expected.relative.display(),
                            filesystem_description(&filesystem)
                        ))
                    })?
                }
                FileSystemIdentity::KioFuse => {
                    let baseline = resolve_kio_fuse_enumerated_stamp(expected_stamp, first_stamp)
                        .map_err(|error| {
                        log_identity_diagnostic(format!(
                            "{error} (relative_path={}; {})",
                            expected.relative.display(),
                            filesystem_description(&filesystem)
                        ))
                    })?;
                    log_kio_fuse_ctime_baseline(
                        &expected.relative,
                        expected_stamp,
                        baseline,
                        "path_handle_fstat",
                    );
                    baseline
                }
                other_filesystem => {
                    let second_metadata = path_handle
                        .metadata()
                        .map_err(|error| format!("cannot recheck audio file: {error}"))?;
                    let second_stamp = stamp(&second_metadata)?;
                    resolve_enumerated_observations(expected_stamp, first_stamp, second_stamp)
                        .map_err(|error| {
                            log_identity_diagnostic(format!(
                                "{error} (relative_path={}; {})",
                                expected.relative.display(),
                                filesystem_description(&other_filesystem)
                            ))
                        })?
                }
            }
        };

        // Reopen the already-validated O_PATH descriptor, not the user path.
        // O_NONBLOCK prevents a replaced FIFO from hanging even if the procfs
        // descriptor semantics are unexpectedly unavailable.
        let readable = OpenOptions::new()
            .read(true)
            .custom_flags(O_CLOEXEC | 0x800) // O_NONBLOCK
            .open(descriptor_path(&path_handle))
            .map_err(|error| format!("cannot open validated audio file: {error}"))?;
        let readable_before = readable
            .metadata()
            .map_err(|error| format!("cannot inspect opened audio file: {error}"))?;
        let readable_before_stamp = stamp(&readable_before)?;
        if kio_fuse && same_except_ctime(expected_stamp, readable_before_stamp) {
            log_kio_fuse_ctime_baseline(
                &expected.relative,
                expected_stamp,
                readable_before_stamp,
                "readable_descriptor_fstat",
            );
            expected_stamp = readable_before_stamp;
        }
        if readable_before_stamp != expected_stamp {
            return Err(log_identity_diagnostic(format!(
                "audio file identity changed while opening for parsing (relative_path={}): {}",
                expected.relative.display(),
                stamp_mismatch(
                    "readable_descriptor_fstat_before",
                    expected_stamp,
                    readable_before_stamp
                )
            )));
        }

        // Keep a duplicate descriptor solely to fstat the exact readable
        // object after the parser returns its BufReader. This distinguishes
        // changes reported for that open handle from a refreshed name lookup.
        let readable_probe = readable.try_clone().map_err(|error| {
            format!("cannot retain audio descriptor for identity check: {error}")
        })?;
        let result = parse(BufReader::new(readable));

        let opened_after = path_handle
            .metadata()
            .map_err(|error| format!("cannot recheck opened audio file: {error}"))?;
        let entry_after = open_child(&parent, &leaf).and_then(|entry| {
            entry
                .metadata()
                .map_err(|error| format!("cannot recheck audio directory entry: {error}"))
        })?;
        let readable_after = readable_probe
            .metadata()
            .map_err(|error| format!("cannot recheck readable audio descriptor: {error}"))?;
        let opened_after_stamp = stamp(&opened_after)?;
        let entry_after_stamp = stamp(&entry_after)?;
        let readable_after_stamp = stamp(&readable_after)?;
        let force_sync_after_stamp = if cifs_force_sync_used {
            Some(force_sync_stamp(&path_handle).map_err(|error| {
                log_identity_diagnostic(format!(
                    "audio file changed during metadata extraction (relative_path={}): {}; {}; {}; statx_force_sync_after_error={error}",
                    expected.relative.display(),
                    stamp_mismatch("path_handle_fstat_after", expected_stamp, opened_after_stamp),
                    stamp_mismatch(
                        "readable_descriptor_fstat_after",
                        expected_stamp,
                        readable_after_stamp
                    ),
                    stamp_mismatch("directory_entry_fstat_after", expected_stamp, entry_after_stamp)
                ))
            })?)
        } else {
            None
        };
        let force_sync_entry_after = if cifs_force_sync_used {
            Some(force_sync_named_entry(&parent, &leaf).map_err(|error| {
                log_identity_diagnostic(format!(
                    "audio file changed during metadata extraction (relative_path={}): {}; {}; {}; directory_entry_statx_force_sync_after_error={error}",
                    expected.relative.display(),
                    stamp_mismatch("path_handle_fstat_after", expected_stamp, opened_after_stamp),
                    stamp_mismatch(
                        "readable_descriptor_fstat_after",
                        expected_stamp,
                        readable_after_stamp
                    ),
                    stamp_mismatch("directory_entry_fstat_after", expected_stamp, entry_after_stamp)
                ))
            })?)
        } else {
            None
        };
        let post_parse_ctime_drift = kio_fuse
            && [opened_after_stamp, entry_after_stamp, readable_after_stamp]
                .into_iter()
                .any(|observed| observed.4 != expected_stamp.4);
        if post_parse_ctime_drift {
            eprintln!(
                "[sonante-sqlite-catalog] KIO FUSE synthetic ctime changed after the pre-extraction baseline; rejecting the result without a post-parse rebaseline (relative_path={}): {}; {}; {}; baseline_ctime={}",
                expected.relative.display(),
                stamp_mismatch("path_handle_fstat_after", expected_stamp, opened_after_stamp),
                stamp_mismatch("readable_descriptor_fstat_after", expected_stamp, readable_after_stamp),
                stamp_mismatch("directory_entry_fstat_after", expected_stamp, entry_after_stamp),
                format_ns(expected_stamp.4)
            );
        }
        if !stamp_matches_after_extraction(expected_stamp, opened_after_stamp)
            || !stamp_matches_after_extraction(expected_stamp, entry_after_stamp)
            || !stamp_matches_after_extraction(expected_stamp, readable_after_stamp)
            || force_sync_after_stamp.is_some_and(|stamp| stamp != expected_stamp)
            || force_sync_entry_after
                .is_some_and(|(stamp, is_regular, _)| stamp != expected_stamp || !is_regular)
            || entry_after.file_type().is_symlink()
            || !entry_after.is_file()
        {
            return Err(log_identity_diagnostic(format!(
                "audio file changed during metadata extraction (relative_path={}): {}; {}; {}; {}; {}; {}",
                expected.relative.display(),
                stamp_mismatch(
                    "path_handle_fstat_after",
                    expected_stamp,
                    opened_after_stamp
                ),
                stamp_mismatch(
                    "readable_descriptor_fstat_after",
                    expected_stamp,
                    readable_after_stamp
                ),
                format!(
                    "{}; directory_entry_type=symlink:{}; directory_entry_regular:{}",
                    stamp_mismatch(
                        "directory_entry_fstat_after",
                        expected_stamp,
                        entry_after_stamp
                    ),
                    entry_after.file_type().is_symlink(),
                    entry_after.is_file()
                ),
                filesystem_description(&filesystem),
                force_sync_after_stamp.map_or_else(
                    || "cifs_post_force_sync=not_needed".to_owned(),
                    |stamp| stamp_mismatch("path_handle_statx_force_sync_after", expected_stamp, stamp)
                ),
                force_sync_entry_after.map_or_else(
                    || "directory_entry_statx_force_sync_after=not_needed".to_owned(),
                    |(stamp, is_regular, is_symlink)| format!(
                        "{}; directory_entry_force_sync_type=symlink:{}; regular:{}",
                        stamp_mismatch("directory_entry_statx_force_sync_after", expected_stamp, stamp),
                        is_symlink,
                        is_regular
                    )
                )
            )));
        }
        Ok(result)
    }

    /// Open a cataloged file through descriptor-anchored directories for a
    /// bounded on-demand read. The catalog persists only size/mtime, so bind
    /// this read to those values and then retain the complete observed stamp
    /// for the lifetime of the descriptor. The path is never reopened by name.
    pub(crate) fn with_verified_file<T, F>(
        root: &Path,
        relative: &Path,
        expected_size: i64,
        expected_mtime_ns: i64,
        read: F,
    ) -> Result<T>
    where
        F: FnOnce(BufReader<File>, u64) -> T,
    {
        let (parent, leaf) = open_parent(root, relative)?;
        let path_handle = open_child(&parent, &leaf)?;
        let before = path_handle
            .metadata()
            .map_err(|error| format!("cannot inspect cataloged file: {error}"))?;
        if before.file_type().is_symlink() || !before.is_file() {
            return Err("cataloged entry is no longer a regular file".into());
        }
        let expected = stamp(&before)?;
        if expected.2 != expected_size || expected.3 != expected_mtime_ns {
            return Err("cataloged file changed before on-demand read".into());
        }
        let readable = OpenOptions::new()
            .read(true)
            .custom_flags(O_CLOEXEC | 0x800)
            .open(descriptor_path(&path_handle))
            .map_err(|error| format!("cannot open validated cataloged file: {error}"))?;
        if stamp(
            &readable
                .metadata()
                .map_err(|error| format!("cannot inspect opened file: {error}"))?,
        )? != expected
        {
            return Err("cataloged file identity changed while opening".into());
        }

        let length = expected.2.max(0) as u64;
        let result = read(BufReader::new(readable), length);
        let opened_after = path_handle
            .metadata()
            .map_err(|error| format!("cannot recheck opened cataloged file: {error}"))?;
        let entry_after = open_child(&parent, &leaf).and_then(|entry| {
            entry
                .metadata()
                .map_err(|error| format!("cannot recheck cataloged directory entry: {error}"))
        })?;
        if stamp(&opened_after)? != expected
            || stamp(&entry_after)? != expected
            || entry_after.file_type().is_symlink()
            || !entry_after.is_file()
        {
            return Err("cataloged file changed during on-demand read".into());
        }
        Ok(result)
    }

    /// Return a retained descriptor for a cataloged regular file. The
    /// descriptor is opened beneath anchored directory handles and its full
    /// observed identity is checked before returning. Consumers keep this
    /// handle instead of reopening the path; `identity_matches` can then
    /// detect in-place mutation while the handle remains alive.
    pub(crate) fn open_verified_file(
        root: &Path,
        relative: &Path,
        expected_size: i64,
        expected_mtime_ns: i64,
    ) -> Result<(File, (u64, u64, i64, i64, i64))> {
        with_verified_file(
            root,
            relative,
            expected_size,
            expected_mtime_ns,
            |reader, _| {
                let metadata = reader
                    .get_ref()
                    .metadata()
                    .map_err(|error| format!("cannot inspect opened cataloged file: {error}"))?;
                let identity = stamp(&metadata)?;
                let file = reader
                    .get_ref()
                    .try_clone()
                    .map_err(|error| format!("cannot retain opened cataloged file: {error}"))?;
                Ok((file, identity))
            },
        )?
    }

    /// True when the filesystem under `file` reports a device number that
    /// is not stable across mounts (NFS), so it cannot be part of an identity.
    pub(crate) fn device_number_is_unstable(file: &File) -> bool {
        #[cfg(test)]
        if super::TREAT_AS_NFS.get() {
            return true;
        }
        filesystem_identity(file) == FileSystemIdentity::Nfs
    }

    pub(crate) fn identity_matches(file: &File, expected: (u64, u64, i64, i64, i64)) -> bool {
        file.metadata()
            .ok()
            .and_then(|metadata| stamp(&metadata).ok())
            == Some(expected)
    }

    struct ReplacementTemp {
        directory: File,
        name: CString,
        file: Option<File>,
        committed: bool,
    }

    impl Drop for ReplacementTemp {
        fn drop(&mut self) {
            self.file.take();
            if !self.committed {
                unsafe {
                    unlinkat(self.directory.as_raw_fd(), self.name.as_ptr(), 0);
                }
            }
        }
    }

    /// Replace one cataloged file through its anchored parent descriptor.
    /// The transformation callback must validate its caller's revision and
    /// preserve required file metadata. This function owns the final identity
    /// checks, sibling staging file, atomic rename, and directory sync.
    pub(crate) fn replace_verified_file<T, F>(
        root: &Path,
        relative: &Path,
        expected_size: i64,
        expected_mtime_ns: i64,
        transform: F,
    ) -> std::result::Result<
        super::super::TrackFileReplaceSuccess<T>,
        super::super::TrackFileReplaceFailure,
    >
    where
        F: FnOnce(&mut File, &mut File, &fs::Metadata) -> std::result::Result<std::ops::ControlFlow<T, T>, String>,
    {
        replace_verified_file_with_sync(root, relative, expected_size, expected_mtime_ns, transform, File::sync_all)
    }

    pub(super) fn replace_verified_file_with_sync<T, F>(
        root: &Path,
        relative: &Path,
        expected_size: i64,
        expected_mtime_ns: i64,
        transform: F,
        sync_parent: impl FnOnce(&File) -> std::io::Result<()>,
    ) -> std::result::Result<
        super::super::TrackFileReplaceSuccess<T>,
        super::super::TrackFileReplaceFailure,
    >
    where
        F: FnOnce(&mut File, &mut File, &fs::Metadata) -> std::result::Result<std::ops::ControlFlow<T, T>, String>,
    {
        let fail = |message: String, committed| super::super::TrackFileReplaceFailure {
            message,
            committed,
        };
        let (directory, leaf) = open_parent(root, relative).map_err(|error| fail(error, false))?;
        let original_name = CString::new(leaf.as_bytes())
            .map_err(|_| fail("unsafe file name for replacement".into(), false))?;
        let path_handle = open_child(&directory, &leaf).map_err(|error| fail(error, false))?;
        let before = path_handle.metadata().map_err(|error| {
            fail(
                format!("cannot inspect file before replacement: {error}"),
                false,
            )
        })?;
        if before.file_type().is_symlink() || !before.is_file() {
            return Err(fail(
                "cataloged entry is no longer a regular file".into(),
                false,
            ));
        }
        let expected = stamp(&before).map_err(|error| fail(error, false))?;
        if expected.2 != expected_size || expected.3 != expected_mtime_ns {
            return Err(fail("cataloged file changed before tag edit".into(), false));
        }
        let mut original = OpenOptions::new()
            .read(true)
            .custom_flags(O_CLOEXEC | 0x800)
            .open(descriptor_path(&path_handle))
            .map_err(|error| fail(format!("cannot open validated file: {error}"), false))?;
        if stamp(
            &original
                .metadata()
                .map_err(|error| fail(format!("cannot inspect opened file: {error}"), false))?,
        )
        .map_err(|error| fail(error, false))?
            != expected
        {
            return Err(fail(
                "file identity changed while opening for tag edit".into(),
                false,
            ));
        }

        let (name, file) = create_replacement_temp(&directory, &original_name)
            .map_err(|error| fail(error, false))?;
        let mut temp = ReplacementTemp {
            directory,
            name,
            file: Some(file),
            committed: false,
        };
        let temp_file = temp
            .file
            .as_mut()
            .ok_or_else(|| fail("staged tag file is unavailable".into(), false))?;
        let transformed =
            transform(&mut original, temp_file, &before).map_err(|error| fail(error, false))?;
        if transformed.is_continue() {
            let temp_file = temp
                .file
                .as_mut()
                .ok_or_else(|| fail("staged tag file is unavailable".into(), false))?;
            temp_file
                .flush()
                .map_err(|error| fail(format!("cannot flush staged file: {error}"), false))?;
            temp_file
                .sync_all()
                .map_err(|error| fail(format!("cannot sync staged file: {error}"), false))?;
            let staged_file = temp
                .file
                .as_ref()
                .ok_or_else(|| fail("staged tag file is unavailable".into(), false))?;
            let staged = staged_file
                .metadata()
                .map_err(|error| fail(format!("cannot inspect staged file: {error}"), false))?;
            if !staged.is_file() {
                return Err(fail(
                    "staged replacement is not a regular file".into(),
                    false,
                ));
            }
            if staged.len() == 0 {
                return Err(fail("staged media replacement is empty".into(), false));
            }
        }

        let current = path_handle
            .metadata()
            .map_err(|error| fail(format!("cannot recheck original file: {error}"), false))?;
        let entry = open_child(&temp.directory, &leaf)
            .and_then(|entry| {
                entry
                    .metadata()
                    .map_err(|error| format!("cannot recheck original directory entry: {error}"))
            })
            .map_err(|error| fail(error, false))?;
        let (current_parent, current_leaf) =
            open_parent(root, relative).map_err(|error| fail(error, false))?;
        let old_parent_meta = temp
            .directory
            .metadata()
            .map_err(|error| fail(format!("cannot inspect source directory: {error}"), false))?;
        let new_parent_meta = current_parent
            .metadata()
            .map_err(|error| fail(format!("cannot recheck source directory: {error}"), false))?;
        let current_leaf_c = CString::new(current_leaf.as_bytes())
            .map_err(|_| fail("unsafe file name for replacement".into(), false))?;
        let current_named = open_child(&current_parent, &current_leaf)
            .and_then(|entry| {
                entry
                    .metadata()
                    .map_err(|error| format!("cannot recheck current file entry: {error}"))
            })
            .map_err(|error| fail(error, false))?;
        if old_parent_meta.dev() != new_parent_meta.dev()
            || old_parent_meta.ino() != new_parent_meta.ino()
            || stamp(&current).map_err(|error| fail(error, false))? != expected
            || stamp(&entry).map_err(|error| fail(error, false))? != expected
            || stamp(&current_named).map_err(|error| fail(error, false))? != expected
            || entry.file_type().is_symlink()
            || !entry.is_file()
        {
            return Err(fail(
                "file or source directory changed during tag edit".into(),
                false,
            ));
        }

        let transformed = match transformed {
            std::ops::ControlFlow::Break(value) => {
                return Ok(super::super::TrackFileReplaceSuccess {
                    value,
                    metadata: current_named,
                    committed: false,
                });
            }
            std::ops::ControlFlow::Continue(value) => value,
        };

        // Prepare a syncable directory descriptor before rename. The existing
        // traversal descriptor is O_PATH and cannot be fsynced on Linux.
        let sync_directory = open_syncable_directory(&temp.directory).map_err(|error| {
            fail(
                format!("cannot prepare source directory sync: {error}"),
                false,
            )
        })?;

        let rename_result = unsafe {
            renameat(
                temp.directory.as_raw_fd(),
                temp.name.as_ptr(),
                current_parent.as_raw_fd(),
                current_leaf_c.as_ptr(),
            )
        };
        if rename_result != 0 {
            return Err(fail(
                format!(
                    "cannot atomically replace tag file: {}",
                    std::io::Error::last_os_error()
                ),
                false,
            ));
        }
        temp.committed = true;
        if let Err(error) = sync_parent(&sync_directory) {
            return Err(fail(
                format!("tag file replaced but directory durability is unconfirmed: {error}"),
                true,
            ));
        }
        let metadata = temp
            .file
            .as_ref()
            .ok_or_else(|| {
                fail(
                    "tag file replaced but staged handle is unavailable".into(),
                    true,
                )
            })?
            .metadata()
            .map_err(|error| {
                fail(
                    format!("tag file replaced but final metadata is unavailable: {error}"),
                    true,
                )
            })?;
        Ok(super::super::TrackFileReplaceSuccess {
            value: transformed,
            metadata,
            committed: true,
        })
    }

    /// Conservatively detect a CUE sheet beside an indexed audio member. The
    /// directory is enumerated through its already-open no-follow descriptor,
    /// never by reconstructing a path from the source root.
    pub(crate) fn directory_has_cue(root: &Path, relative: &Path) -> Result<bool> {
        let (directory, _) = open_parent(root, relative)?;
        for entry in fs::read_dir(descriptor_path(&directory))
            .map_err(|error| format!("cannot inspect track directory for CUE sheets: {error}"))?
        {
            let entry =
                entry.map_err(|error| format!("cannot inspect track directory entry: {error}"))?;
            if !entry
                .file_type()
                .map_err(|error| format!("cannot inspect track entry type: {error}"))?
                .is_file()
            {
                continue;
            }
            if entry
                .path()
                .extension()
                .and_then(OsStr::to_str)
                .is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn create_replacement_temp(
        directory: &File,
        _original_name: &CString,
    ) -> Result<(CString, File)> {
        for _ in 0..16 {
            let id = NEXT_REPLACEMENT_ID.fetch_add(1, Ordering::Relaxed);
            let mut random = [0_u8; 16];
            let read = unsafe { getrandom(random.as_mut_ptr(), random.len(), 0) };
            if read != random.len() as isize {
                return Err("cannot obtain randomness for staged tag file".into());
            }
            let suffix = random
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            let name = CString::new(format!(
                ".sonante-sqlite-tags-{}-{id}-{suffix}.tmp",
                std::process::id()
            ))
            .map_err(|_| "invalid generated temporary file name".to_owned())?;
            let fd = unsafe {
                openat(
                    directory.as_raw_fd(),
                    name.as_ptr(),
                    O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC | libc::O_NOFOLLOW,
                    0o600,
                )
            };
            if fd >= 0 {
                return Ok((name, unsafe { File::from_raw_fd(fd) }));
            }
            if std::io::Error::last_os_error().raw_os_error() != Some(EEXIST) {
                return Err("cannot create staged tag file in source directory".into());
            }
        }
        Err("cannot allocate a unique staged tag file".into())
    }

    /// How long a file must have been left alone before it is taken as whole.
    const SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

    /// Whether some process still has the file open for writing. A read lease is
    /// refused while there is a writer; filesystems and owners without leases
    /// answer otherwise and are judged by the quiet period alone.
    fn open_for_writing(file: &File) -> bool {
        const F_SETSIG: i32 = 10;
        let fd = file.as_raw_fd();
        unsafe {
            // Were the lease broken before it is given back, the default signal
            // would end the process; SIGURG is ignored unless asked for.
            if libc::fcntl(fd, F_SETSIG, libc::SIGURG) != 0 { return false; }
            if libc::fcntl(fd, libc::F_SETLEASE, libc::F_RDLCK) != 0 {
                return std::io::Error::last_os_error().raw_os_error() == Some(libc::EAGAIN);
            }
            libc::fcntl(fd, libc::F_SETLEASE, libc::F_UNLCK);
        }
        false
    }

    /// The file as it is now below the root, once nobody is writing it: a regular
    /// file, not a link, untouched for `SETTLE` (waiting for that if it has just
    /// been saved) and not open for writing.
    pub(crate) fn settled_file(root: &Path, relative: &Path) -> Result<DiskFile> {
        let look = || -> Result<DiskFile> {
            let (parent, leaf) = open_parent(root, relative)?;
            let handle = open_child(&parent, &leaf)?;
            let metadata = handle.metadata().map_err(|error| format!("cannot inspect audio file: {error}"))?;
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err("audio entry is no longer a regular file".into());
            }
            let (device, inode, size, mtime_ns, ctime_ns) = catalog_stamp(&handle, &metadata)?;
            Ok(DiskFile { relative: relative.to_path_buf(), size, mtime_ns, device, inode, ctime_ns })
        };
        let same = |a: &DiskFile, b: &DiskFile| (a.inode, a.size, a.mtime_ns, a.ctime_ns) == (b.inode, b.size, b.mtime_ns, b.ctime_ns);
        let mut file = look()?;
        let changed = std::time::UNIX_EPOCH + std::time::Duration::from_nanos(file.mtime_ns.max(file.ctime_ns).max(0) as u64);
        // A server clock ahead of this one makes the age unknown: wait the whole period.
        let age = std::time::SystemTime::now().duration_since(changed).unwrap_or_default();
        if age < SETTLE {
            std::thread::sleep(SETTLE - age);
            let now = look()?;
            if !same(&file, &now) { return Err("audio file is still being written".into()); }
            file = now;
        }
        let (parent, leaf) = open_parent(root, relative)?;
        let handle = open_child(&parent, &leaf)?;
        let readable = OpenOptions::new().read(true).custom_flags(O_CLOEXEC | 0x800)
            .open(descriptor_path(&handle))
            .map_err(|error| format!("cannot open validated audio file: {error}"))?;
        if open_for_writing(&readable) { return Err("audio file is still being written".into()); }
        Ok(file)
    }

    /// Verify that a cataloged file is still a regular file reachable below
    /// the anchored source root. The returned path is for consumers such as
    /// MPD that must open the file themselves; callers should keep the check
    /// immediately adjacent to handing the path to that consumer.
    pub(crate) fn verify_relative_file(
        root: &Path,
        relative: &Path,
        expected_size: i64,
        expected_mtime_ns: i64,
    ) -> Result<PathBuf> {
        let (parent, leaf) = open_parent(root, relative)?;
        let path_handle = open_child(&parent, &leaf)?;
        let before = path_handle
            .metadata()
            .map_err(|error| format!("cannot inspect audio file: {error}"))?;
        if before.file_type().is_symlink() || !before.is_file() {
            return Err("audio entry is no longer a regular file".into());
        }
        let expected = stamp(&before)?;
        if expected.2 != expected_size || expected.3 != expected_mtime_ns {
            return Err("audio file changed since it was indexed".into());
        }

        // Opening the descriptor target confirms the current object is
        // readable without resolving the user supplied path a second time.
        let readable = OpenOptions::new()
            .read(true)
            .custom_flags(O_CLOEXEC | 0x800)
            .open(descriptor_path(&path_handle))
            .map_err(|error| format!("cannot open validated audio file: {error}"))?;
        if stamp(
            &readable
                .metadata()
                .map_err(|error| format!("cannot inspect opened audio file: {error}"))?,
        )? != expected
        {
            return Err("audio file identity changed while opening".into());
        }
        let entry_after = open_child(&parent, &leaf)?
            .metadata()
            .map_err(|error| format!("cannot recheck audio directory entry: {error}"))?;
        if stamp(&entry_after)? != expected
            || entry_after.file_type().is_symlink()
            || !entry_after.is_file()
        {
            return Err("audio file changed while validating playback".into());
        }
        Ok(root.join(relative))
    }

    fn walk_dir<
        F: FnMut(&Path) -> Result<()>,
        G: FnMut(&Path) -> Result<()>,
        H: FnMut(usize, usize, usize),
    >(
        dir: &File,
        relative_dir: &Path,
        out: &mut WalkResult,
        before_open: &mut F,
        before_metadata: &mut G,
        progress: &mut H,
    ) -> Result<()> {
        // Enumerate through the already-open directory descriptor. Every name
        // is then resolved relative to that descriptor with O_NOFOLLOW.
        let entries = fs::read_dir(descriptor_path(dir))
            .map_err(|e| format!("cannot enumerate opened directory: {e}"))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("directory entry failed: {e}"))?;
            let name = entry.file_name();
            let relative = relative_dir.join(&name);
            if !relative
                .components()
                .all(|component| matches!(component, Component::Normal(_)))
            {
                return Err("unsafe relative path from directory entry".into());
            }
            before_open(&relative)?;
            let opened = open_child(dir, &name)?;
            before_metadata(&relative)?;
            let metadata = opened
                .metadata()
                .map_err(|e| format!("cannot inspect opened entry: {e}"))?;
            out.entries += 1;
            if out.entries % 64 == 0 {
                progress(out.entries, out.files_examined, out.files.len());
            }

            // O_PATH|O_NOFOLLOW opens a symlink itself on Linux. It is
            // intentionally ignored and never resolved to its target.
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                walk_dir(
                    &opened,
                    &relative,
                    out,
                    before_open,
                    before_metadata,
                    progress,
                )?;
                continue;
            }
            if !metadata.is_file() {
                continue;
            }

            out.files_examined += 1;
            let size = i64::try_from(metadata.len())
                .map_err(|_| "file too large for SQLite integer".to_string())?;
            let (device, inode, _, mtime_ns, ctime_ns) = catalog_stamp(&opened, &metadata)?;
            let file = DiskFile {
                relative: relative.clone(),
                size,
                mtime_ns,
                device,
                inode,
                ctime_ns,
            };
            if is_audio(&relative) {
                out.files.push(file);
            } else if is_cue(&relative) {
                out.cue_files.push(file);
            } else if is_sacd_candidate(&relative) {
                out.sacd_files.push(file);
            }
        }
        Ok(())
    }

    fn walk_impl<F, G, H>(
        root: &Path,
        expected_identity: Option<&str>,
        mut before_open: F,
        mut before_metadata: G,
        mut progress: H,
    ) -> Result<WalkResult>
    where
        F: FnMut(&Path) -> Result<()>,
        G: FnMut(&Path) -> Result<()>,
        H: FnMut(usize, usize, usize),
    {
        let root_fd = open_root(root)?;
        if let Some(expected_identity) = expected_identity {
            if index_source_identity(&root_fd)? != expected_identity {
                return Err("SQLITE_WIZARD_SOURCE_CHANGED".into());
            }
        }
        let mut out = WalkResult::default();
        walk_dir(
            &root_fd,
            Path::new(""),
            &mut out,
            &mut before_open,
            &mut before_metadata,
            &mut progress,
        )?;
        progress(out.entries, out.files_examined, out.files.len());
        out.files.sort_by(|a, b| a.relative.cmp(&b.relative));
        out.cue_files.sort_by(|a, b| a.relative.cmp(&b.relative));
        out.sacd_files.sort_by(|a, b| a.relative.cmp(&b.relative));
        Ok(out)
    }

    pub(crate) fn walk(root: &Path) -> Result<WalkResult> {
        walk_impl(root, None, |_| Ok(()), |_| Ok(()), |_, _, _| {})
    }

    pub(crate) fn walk_with_progress<F>(root: &Path, progress: F) -> Result<WalkResult>
    where
        F: FnMut(usize, usize, usize),
    {
        walk_impl(root, None, |_| Ok(()), |_| Ok(()), progress)
    }

    pub(crate) fn walk_with_index_source_identity<F>(
        root: &Path,
        expected_identity: &str,
        progress: F,
    ) -> Result<WalkResult>
    where
        F: FnMut(usize, usize, usize),
    {
        walk_impl(root, Some(expected_identity), |_| Ok(()), |_| Ok(()), progress)
    }

    #[cfg(test)]
    pub(crate) fn walk_with_hook<F: FnMut(&Path)>(root: &Path, mut hook: F) -> Result<WalkResult> {
        walk_impl(
            root,
            None,
            |path| {
                hook(path);
                Ok(())
            },
            |_| Ok(()),
            |_, _, _| {},
        )
    }

    #[cfg(test)]
    pub(crate) fn walk_with_failure_after(root: &Path, entry_count: usize) -> Result<WalkResult> {
        let mut visited = 0;
        walk_impl(
            root,
            None,
            |_| {
                visited += 1;
                if visited == entry_count {
                    Err(format!(
                        "injected directory enumeration error after {} entries",
                        visited - 1
                    ))
                } else {
                    Ok(())
                }
            },
            |_| Ok(()),
            |_, _, _| {},
        )
    }

    #[cfg(test)]
    pub(crate) fn walk_with_metadata_failure(
        root: &Path,
        failed_relative: &Path,
    ) -> Result<WalkResult> {
        walk_impl(
            root,
            None,
            |_| Ok(()),
            |relative| {
                if relative == failed_relative {
                    Err("injected file metadata error".into())
                } else {
                    Ok(())
                }
            },
            |_, _, _| {},
        )
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::super::DiskFile;
    use super::super::{Result, WalkResult};
    use std::path::{Path, PathBuf};
    use std::{fs::File, io::BufReader};

    pub(crate) fn walk(_root: &Path) -> Result<WalkResult> {
        Err("secure descriptor-anchored scanning is currently supported only on Linux".into())
    }

    pub(crate) fn walk_with_progress<F>(_root: &Path, _progress: F) -> Result<WalkResult>
    where
        F: FnMut(usize, usize, usize),
    {
        Err("secure descriptor-anchored scanning is currently supported only on Linux".into())
    }

    pub(crate) fn with_open_file<T, F>(_root: &Path, _expected: &DiskFile, _parse: F) -> Result<T>
    where
        F: FnOnce(BufReader<File>) -> T,
    {
        Err("secure descriptor-anchored file opening is currently supported only on Linux".into())
    }

    pub(crate) fn with_verified_file<T, F>(
        _root: &Path,
        _relative: &Path,
        _expected_size: i64,
        _expected_mtime_ns: i64,
        _read: F,
    ) -> Result<T>
    where
        F: FnOnce(BufReader<File>, u64) -> T,
    {
        Err("secure descriptor-anchored file opening is currently supported only on Linux".into())
    }

    pub(crate) fn open_verified_file(
        _root: &Path,
        _relative: &Path,
        _expected_size: i64,
        _expected_mtime_ns: i64,
    ) -> Result<(File, (u64, u64, i64, i64, i64))> {
        Err("secure descriptor-anchored file opening is currently supported only on Linux".into())
    }

    pub(crate) fn identity_matches(_file: &File, _expected: (u64, u64, i64, i64, i64)) -> bool {
        false
    }

    pub(crate) fn device_number_is_unstable(_file: &File) -> bool {
        false
    }

    pub(crate) fn verify_relative_file(
        _root: &Path,
        _relative: &Path,
        _expected_size: i64,
        _expected_mtime_ns: i64,
    ) -> Result<PathBuf> {
        Err("secure descriptor-anchored file checks are currently supported only on Linux".into())
    }

    pub(crate) fn settled_file(_root: &Path, _relative: &Path) -> Result<DiskFile> {
        Err("secure descriptor-anchored file checks are currently supported only on Linux".into())
    }

    pub(crate) fn directory_has_cue(_root: &Path, _relative: &Path) -> Result<bool> {
        Err("secure CUE checks are currently supported only on Linux".into())
    }

    pub(crate) fn replace_verified_file<T, F>(
        _root: &Path,
        _relative: &Path,
        _expected_size: i64,
        _expected_mtime_ns: i64,
        _transform: F,
    ) -> std::result::Result<
        super::super::TrackFileReplaceSuccess<T>,
        super::super::TrackFileReplaceFailure,
    >
    where
        F: FnOnce(&mut File, &mut File, &std::fs::Metadata) -> std::result::Result<std::ops::ControlFlow<T, T>, String>,
    {
        Err(super::super::TrackFileReplaceFailure {
            message:
                "secure descriptor-anchored file replacement is currently supported only on Linux"
                    .into(),
            committed: false,
        })
    }

    pub(crate) fn read_relative_file(
        _root: &Path,
        _relative: &Path,
        _max_bytes: usize,
    ) -> Result<Option<Vec<u8>>> {
        Err("secure descriptor-anchored file reads are currently supported only on Linux".into())
    }
}

#[cfg(target_os = "linux")]
pub(crate) use platform::{capture_index_source_identity, walk_with_index_source_identity};

#[cfg(not(target_os = "linux"))]
pub(crate) fn capture_index_source_identity(_: &Path) -> Result<String> {
    Err("secure source identity is currently supported only on Linux".into())
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn walk_with_index_source_identity<F>(
    _: &Path,
    _: &str,
    _: F,
) -> Result<super::WalkResult>
where
    F: FnMut(usize, usize, usize),
{
    Err("secure descriptor-anchored scanning is currently supported only on Linux".into())
}

#[cfg(target_os = "linux")]
pub(crate) use platform::{trash_file_absent, trash_origin};

#[cfg(not(target_os = "linux"))]
pub(crate) fn trash_origin(_: &Path) -> Result<String> {
    Err("source origin proof requires Linux".into())
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn trash_file_absent(_: &Path, _: &Path) -> Result<bool> {
    Err("source origin proof requires Linux".into())
}

// Lets a test stand a local directory in for a network share.
#[cfg(test)]
thread_local!(pub(crate) static TREAT_AS_NFS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

pub(crate) use platform::walk_with_progress;
pub(crate) use platform::{
    device_number_is_unstable, directory_has_cue, identity_matches, open_verified_file, read_relative_file,
    replace_verified_file, settled_file, verify_relative_file, walk, with_open_file, with_verified_file,
};

#[cfg(all(test, target_os = "linux"))]
pub(crate) use platform::walk_with_hook;

#[cfg(all(test, target_os = "linux"))]
pub(crate) use platform::{walk_with_failure_after, walk_with_metadata_failure};

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::platform::{
        catalog_stamp, fd_mount_id, filesystem_identity, filesystem_magic, force_sync_named_entry,
        force_sync_stamp, mount_type_for_id, resolve_cifs_enumerated_stamp,
        resolve_kio_fuse_enumerated_stamp, resolve_nfs_enumerated_stamp, stamp, stamp_matches_after_extraction, stamp_mismatch,
        verify_enumerated_stamp, FileSystemIdentity, CIFS_SUPER_MAGIC, FUSE_SUPER_MAGIC, NFS_SUPER_MAGIC,
    };
    use super::*;
    use crate::DiskFile;
    use std::{
        fs,
        io::Read,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "sonante-sqlite-scanner-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn path(&self, relative: &str) -> PathBuf {
            self.0.join(relative)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn replacement_refuses_empty_media_and_distinguishes_commit_failures() {
        use std::{io::Write, ops::ControlFlow, os::unix::fs::MetadataExt};

        let temp = TempDir::new();
        let relative = Path::new("track.flac");
        let path = temp.0.join(relative);
        let original = include_bytes!("fixtures/synthetic.flac");
        fs::write(&path, original).unwrap();
        let before = fs::metadata(&path).unwrap();
        let (_, _, size, mtime, ..) = stamp(&before).unwrap();

        for empty in [true, false] {
            let error = replace_verified_file(&temp.0, relative, size, mtime, |_, staged, _| {
                if empty {
                    Ok(ControlFlow::Continue(()))
                } else {
                    staged.write_all(&original[..8]).unwrap();
                    Err("injected failure after partial staging".into())
                }
            }).err().unwrap();
            assert!(!error.committed);
            assert!(error.message.contains(if empty { "empty" } else { "partial staging" }));
            assert_eq!(fs::read(&path).unwrap(), original.as_slice());
            assert_eq!(fs::metadata(&path).unwrap().ino(), before.ino());
            assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
        }

        let error = super::platform::replace_verified_file_with_sync(
            &temp.0, relative, size, mtime,
            |_, staged, _| {
                staged.write_all(original).unwrap();
                Ok(ControlFlow::Continue(()))
            },
            |_| Err(std::io::Error::other("injected directory sync failure")),
        ).err().unwrap();
        assert!(error.committed);
        assert!(error.message.contains("durability is unconfirmed"));
        assert_eq!(fs::read(&path).unwrap(), original.as_slice());
        assert_ne!(fs::metadata(&path).unwrap().ino(), before.ino());
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
    }

    #[test]
    fn unchanged_replacement_revalidates_identity_after_transform() {
        use std::{ops::ControlFlow, os::unix::fs::MetadataExt};

        let temp = TempDir::new();
        let relative = Path::new("track.flac");
        let path = temp.0.join(relative);
        let original = include_bytes!("fixtures/synthetic.flac");
        fs::write(&path, original).unwrap();
        let before = fs::metadata(&path).unwrap();
        let (_, _, size, mtime, ..) = stamp(&before).unwrap();
        let moved = temp.path("moved.flac");
        let error = replace_verified_file(&temp.0, relative, size, mtime, |_, _, _| {
            fs::rename(&path, &moved).unwrap();
            fs::write(&path, original).unwrap();
            Ok(ControlFlow::Break(()))
        }).err().unwrap();
        assert!(!error.committed);
        assert!(error.message.contains("changed during tag edit"));
        assert_eq!(fs::metadata(&moved).unwrap().ino(), before.ino());
        assert_eq!(fs::read(&moved).unwrap(), original.as_slice());
        assert_eq!(fs::read(&path).unwrap(), original.as_slice());
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 2);
    }

    #[test]
    fn descriptor_scan_enumerates_normal_nested_directories() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root/nested")).unwrap();
        fs::write(temp.path("root/one.flac"), b"one").unwrap();
        fs::write(temp.path("root/nested/two.wav"), b"two").unwrap();
        fs::write(temp.path("root/ignore.txt"), b"other").unwrap();

        let result = walk(&fs::canonicalize(temp.path("root")).unwrap()).unwrap();
        assert_eq!(
            result
                .files
                .iter()
                .map(|f| f.relative.as_path())
                .collect::<Vec<_>>(),
            [Path::new("nested/two.wav"), Path::new("one.flac")]
        );
        assert_eq!(result.files_examined, 3);
    }

    #[test]
    fn static_internal_and_external_symlinks_are_not_followed() {
        use std::os::unix::fs::symlink;
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root/inside")).unwrap();
        fs::create_dir_all(temp.path("outside")).unwrap();
        fs::write(temp.path("root/inside/internal.flac"), b"inside").unwrap();
        fs::write(temp.path("outside/external.flac"), b"outside").unwrap();
        symlink(temp.path("root/inside"), temp.path("root/internal-link")).unwrap();
        symlink(temp.path("outside"), temp.path("root/external-link")).unwrap();
        symlink(
            temp.path("outside/external.flac"),
            temp.path("root/external-file.flac"),
        )
        .unwrap();

        let result = walk(&fs::canonicalize(temp.path("root")).unwrap()).unwrap();
        assert_eq!(result.files.len(), 1);
        assert_eq!(result.files[0].relative, Path::new("inside/internal.flac"));
    }

    #[test]
    fn replacing_a_listed_directory_with_external_symlink_is_not_followed() {
        use std::os::unix::fs::symlink;
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root/swap")).unwrap();
        fs::create_dir_all(temp.path("outside")).unwrap();
        fs::write(temp.path("outside/escape.flac"), b"outside").unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        let moved = temp.path("outside/moved-original");
        let link_target = temp.path("outside");

        let result = walk_with_hook(&root, |relative| {
            if relative == Path::new("swap") && temp.path("root/swap").is_dir() {
                fs::rename(temp.path("root/swap"), &moved).unwrap();
                symlink(&link_target, temp.path("root/swap")).unwrap();
            }
        })
        .unwrap();
        assert!(!result
            .files
            .iter()
            .any(|file| file.relative == Path::new("swap/escape.flac")));
    }

    #[test]
    fn directory_removed_after_enumeration_fails_the_whole_scan() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root/gone")).unwrap();
        fs::write(temp.path("root/gone/track.flac"), b"track").unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();

        let result = walk_with_hook(&root, |relative| {
            if relative == Path::new("gone") && temp.path("root/gone").exists() {
                fs::remove_dir_all(temp.path("root/gone")).unwrap();
            }
        });
        assert!(result.is_err());
    }

    #[test]
    fn secure_open_rejects_symlink_substitution_before_content_open() {
        use std::os::unix::fs::symlink;
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root")).unwrap();
        fs::write(temp.path("root/track.wav"), b"synthetic WAV bytes").unwrap();
        fs::write(temp.path("outside.wav"), b"external data").unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        let file = walk(&root).unwrap().files.remove(0);
        fs::remove_file(temp.path("root/track.wav")).unwrap();
        symlink(temp.path("outside.wav"), temp.path("root/track.wav")).unwrap();

        let result = with_open_file(&root, &file, |_| ());
        assert!(result.unwrap_err().contains("regular file"));
    }

    #[test]
    fn secure_open_rejects_file_changed_during_parser_callback() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root")).unwrap();
        fs::write(temp.path("root/track.wav"), b"original WAV content").unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        let file = walk(&root).unwrap().files.remove(0);
        let path = temp.path("root/track.wav");

        let result = with_open_file(&root, &file, |mut reader| {
            let mut prefix = [0_u8; 1];
            reader.read_exact(&mut prefix).unwrap();
            fs::write(&path, b"replacement content with different size").unwrap();
        });
        let diagnostic = result.unwrap_err().to_string();
        assert!(diagnostic.contains(
            "changed during metadata extraction (relative_path=track.wav): path_handle_fstat_after"
        ));
        assert!(diagnostic.contains("readable_descriptor_fstat_after"));
        assert!(diagnostic.contains("directory_entry_fstat_after"));
    }

    #[test]
    fn secure_open_rejects_same_size_content_change_even_when_mtime_is_restored() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root")).unwrap();
        let path = temp.path("root/track.wav");
        fs::write(&path, b"original content").unwrap();
        let original_times = fs::metadata(&path).unwrap();
        let original_mtime = original_times.modified().unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        let file = walk(&root).unwrap().files.remove(0);

        let result = with_open_file(&root, &file, |mut reader| {
            let mut prefix = [0_u8; 1];
            reader.read_exact(&mut prefix).unwrap();
            fs::write(&path, b"changed! content").unwrap();
            fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(original_mtime))
                .unwrap();
        });
        let diagnostic = result.unwrap_err().to_string();
        assert!(diagnostic.contains("changed during metadata extraction"));
        assert!(diagnostic.contains("ctime="));
        assert!(!diagnostic.contains("mtime=170"));
    }

    #[test]
    fn secure_open_rejects_regular_file_replacement_during_parser_callback() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root")).unwrap();
        let path = temp.path("root/track.wav");
        let replacement = temp.path("root/replacement.wav");
        fs::write(&path, b"same-size-original").unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        let file = walk(&root).unwrap().files.remove(0);
        fs::write(&replacement, b"same-size-replaced").unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            fs::metadata(&replacement).unwrap().len()
        );

        let result = with_open_file(&root, &file, |mut reader| {
            let mut prefix = [0_u8; 1];
            reader.read_exact(&mut prefix).unwrap();
            fs::rename(&replacement, &path).unwrap();
        });
        let diagnostic = result.unwrap_err().to_string();
        assert!(diagnostic.contains("changed during metadata extraction"));
        assert!(diagnostic.contains("directory_entry_fstat_after[inode="));
    }

    #[test]
    fn secure_open_accepts_unchanged_enumerated_file_and_rejects_real_modifications() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root")).unwrap();
        let path = temp.path("root/track.wav");
        fs::write(&path, b"stable WAV content").unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        let file = walk(&root).unwrap().files.remove(0);

        let contents = with_open_file(&root, &file, |mut reader| {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            bytes
        })
        .unwrap();
        assert_eq!(contents, b"stable WAV content");

        fs::write(&path, b"changed file size and content").unwrap();
        assert!(with_open_file(&root, &file, |_| ())
            .unwrap_err()
            .contains("changed after filesystem enumeration"));
    }

    #[test]
    fn secure_open_rejects_regular_file_replacement_after_enumeration() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root")).unwrap();
        let path = temp.path("root/track.wav");
        fs::write(&path, b"same-size original").unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        let file = walk(&root).unwrap().files.remove(0);
        let replacement = temp.path("root/replacement.wav");
        fs::write(&replacement, b"same-size rewrites").unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            fs::metadata(&replacement).unwrap().len()
        );
        fs::rename(&replacement, &path).unwrap();

        assert!(with_open_file(&root, &file, |_| ())
            .unwrap_err()
            .contains("changed after filesystem enumeration"));
    }

    #[test]
    fn one_transient_attribute_mismatch_is_rechecked_but_stable_changes_and_replacements_fail() {
        let expected = (1, 2, 3, 4, 5);
        let transient = (1, 2, 3, 4, 6);
        let modified = (1, 2, 4, 5, 6);
        let replacement = (1, 99, 3, 4, 5);

        let mut stable = [expected].into_iter();
        assert!(verify_enumerated_stamp(expected, || Ok(stable.next().unwrap())).is_ok());

        let mut refreshed = [transient, expected].into_iter();
        assert!(verify_enumerated_stamp(expected, || Ok(refreshed.next().unwrap())).is_ok());

        let mut changed = [modified, modified].into_iter();
        let changed_error =
            verify_enumerated_stamp(expected, || Ok(changed.next().unwrap())).unwrap_err();
        assert!(changed_error.contains("changed after filesystem enumeration"));
        assert!(changed_error.contains("size=3→4"));
        assert!(changed_error.contains("mtime=0s+4ns→0s+5ns"));
        assert!(changed_error.contains("ctime=0s+5ns→0s+6ns"));

        let mut substituted = [replacement, replacement].into_iter();
        assert!(
            verify_enumerated_stamp(expected, || Ok(substituted.next().unwrap()))
                .unwrap_err()
                .contains("changed after filesystem enumeration")
        );
    }

    #[test]
    fn cifs_ctime_only_drift_uses_a_stable_force_synced_baseline() {
        let expected = (
            8,
            13,
            4096,
            1_700_000_000_123_456_700,
            1_700_000_001_765_432_100,
        );
        let refreshed = (
            8,
            13,
            4096,
            1_700_000_000_123_456_700,
            1_700_000_031_765_432_100,
        );
        assert_eq!(
            resolve_cifs_enumerated_stamp(expected, refreshed, refreshed, refreshed).unwrap(),
            refreshed
        );
        assert_eq!(
            resolve_cifs_enumerated_stamp(expected, expected, refreshed, refreshed).unwrap(),
            refreshed
        );

        let content_change = (8, 13, 4097, expected.3 + 1, refreshed.4);
        let error =
            resolve_cifs_enumerated_stamp(expected, content_change, content_change, content_change)
                .unwrap_err();
        assert!(error.contains("size=4096→4097"));
        assert!(error.contains("mtime="));

        let replacement = (8, 99, expected.2, expected.3, refreshed.4);
        assert!(
            resolve_cifs_enumerated_stamp(expected, replacement, replacement, replacement)
                .unwrap_err()
                .contains("inode=13→99")
        );

        let unstable = (8, 13, 4096, expected.3, refreshed.4 + 1);
        assert!(
            resolve_cifs_enumerated_stamp(expected, refreshed, refreshed, unstable)
                .unwrap_err()
                .contains("force_sync_stability=changed_between_observations")
        );
    }

    #[test]
    fn kio_fuse_rebaselines_only_synthetic_ctime_and_checks_later_identity() {
        let enumerated = (
            59,
            2865,
            229_403_938,
            1_506_041_474_000_000_000,
            1_796_081_876_193_412_276,
        );
        let pre_extraction = (
            59,
            2865,
            229_403_938,
            1_506_041_474_000_000_000,
            1_796_081_906_795_084_065,
        );
        assert_eq!(
            resolve_kio_fuse_enumerated_stamp(enumerated, pre_extraction).unwrap(),
            pre_extraction
        );

        let post_refresh = (
            59,
            2865,
            229_403_938,
            1_506_041_474_000_000_000,
            pre_extraction.4 + 30_000_000_000,
        );
        assert!(!stamp_matches_after_extraction(
            pre_extraction,
            post_refresh
        ));
        assert!(stamp_matches_after_extraction(
            pre_extraction,
            pre_extraction
        ));

        let content_changed_size = (59, 2865, 229_403_939, pre_extraction.3, post_refresh.4);
        assert!(
            resolve_kio_fuse_enumerated_stamp(enumerated, content_changed_size)
                .unwrap_err()
                .contains("size=229403938→229403939")
        );
        assert!(!stamp_matches_after_extraction(
            pre_extraction,
            content_changed_size
        ));

        let content_changed_mtime = (
            59,
            2865,
            pre_extraction.2,
            pre_extraction.3 + 1_000_000_000,
            post_refresh.4,
        );
        assert!(!stamp_matches_after_extraction(
            pre_extraction,
            content_changed_mtime
        ));

        let replacement = (59, 2866, pre_extraction.2, pre_extraction.3, post_refresh.4);
        assert!(resolve_kio_fuse_enumerated_stamp(enumerated, replacement)
            .unwrap_err()
            .contains("inode=2865→2866"));
        assert!(!stamp_matches_after_extraction(pre_extraction, replacement));
    }

    #[test]
    fn nfs_magic_has_its_own_filesystem_identity_constant() {
        assert_eq!(NFS_SUPER_MAGIC, 0x6969);
        assert_ne!(NFS_SUPER_MAGIC, CIFS_SUPER_MAGIC);
        assert_ne!(NFS_SUPER_MAGIC, FUSE_SUPER_MAGIC);
        assert_ne!(FileSystemIdentity::Nfs, FileSystemIdentity::Cifs);
    }

    #[test]
    fn nfs_accepts_a_device_only_difference_and_adopts_the_observed_stamp() {
        let enumerated = (59, 4242, 8192, 1_700_000_000_123_456_700, 1_700_000_000_223_456_700);
        let remounted = (61, 4242, 8192, 1_700_000_000_123_456_700, 1_700_000_000_223_456_700);
        assert_eq!(resolve_nfs_enumerated_stamp(enumerated, enumerated).unwrap(), enumerated);
        assert_eq!(resolve_nfs_enumerated_stamp(enumerated, remounted).unwrap(), remounted);
    }

    #[test]
    fn nfs_still_refuses_any_other_identity_difference() {
        let enumerated = (59, 4242, 8192, 1_700_000_000_123_456_700, 1_700_000_000_223_456_700);
        let cases = [
            ("inode", (61, 4243, 8192, enumerated.3, enumerated.4)),
            ("size", (61, 4242, 8193, enumerated.3, enumerated.4)),
            ("mtime", (61, 4242, 8192, enumerated.3 + 1, enumerated.4)),
            ("ctime", (61, 4242, 8192, enumerated.3, enumerated.4 + 1)),
        ];
        for (field, observed) in cases {
            let error = resolve_nfs_enumerated_stamp(enumerated, observed).unwrap_err();
            assert!(error.contains("audio file changed after filesystem enumeration (NFS)"), "{field}: {error}");
            assert!(error.contains(field), "{field}: {error}");
        }
    }

    #[test]
    fn kio_fuse_mount_type_is_resolved_by_descriptor_mount_id() {
        let fdinfo = "pos:\t0\nflags:\t0100000\nmnt_id:\t47\nino:\t2865\n";
        let mountinfo = concat!(
            "46 25 0:44 / /run/user/1000/kio-fuse-old\\040space rw,nosuid,nodev - fuse.gvfsd-fuse gvfsd-fuse rw,user_id=1000\n",
            "47 25 0:59 / /run/user/1000/kio-fuse-iZIPEe rw,nosuid,nodev - fuse.kio-fuse kio-fuse rw,user_id=1000\n",
        );
        let id = fd_mount_id(fdinfo).unwrap();
        assert_eq!(id, 47);
        assert_eq!(mount_type_for_id(id, mountinfo), Some("fuse.kio-fuse"));
        assert_eq!(mount_type_for_id(46, mountinfo), Some("fuse.gvfsd-fuse"));
        assert_eq!(mount_type_for_id(99, mountinfo), None);
        assert_ne!(FUSE_SUPER_MAGIC, CIFS_SUPER_MAGIC);
    }

    #[test]
    fn real_kio_fuse_file_is_rebaselined_read_only_when_opted_in() {
        let Ok(path) = std::env::var("SONANTE_KIO_FUSE_TEST_FILE") else {
            return;
        };
        let path = PathBuf::from(path);
        let metadata = fs::symlink_metadata(&path).unwrap();
        assert!(metadata.is_file() && !metadata.file_type().is_symlink());
        let descriptor = fs::File::open(&path).unwrap();
        assert_eq!(
            filesystem_identity(&descriptor),
            FileSystemIdentity::KioFuse
        );
        let (device, inode, size, mtime_ns, ctime_ns) =
            catalog_stamp(&descriptor, &metadata).unwrap();
        assert_eq!(
            ctime_ns, 0,
            "KIO FUSE ctime must not be persisted as remote identity"
        );

        let relative = PathBuf::from(path.file_name().unwrap());
        let root = fs::canonicalize(path.parent().unwrap()).unwrap();
        let file = DiskFile {
            relative,
            size,
            mtime_ns,
            device,
            inode,
            ctime_ns,
        };
        with_open_file(&root, &file, |_| ()).unwrap();
    }

    #[test]
    fn real_kio_fuse_directory_opens_first_320_audio_files_read_only_when_opted_in() {
        let Ok(root) = std::env::var("SONANTE_KIO_FUSE_TEST_ROOT") else {
            return;
        };
        let root = fs::canonicalize(root).unwrap();
        let result = walk(&root).unwrap();
        let count = result.files.len().min(320);
        assert!(
            count > 0,
            "the selected KIO FUSE directory has no audio files"
        );
        assert!(result.files.iter().all(|file| file.ctime_ns == 0));
        for file in result.files.iter().take(count) {
            with_open_file(&root, file, |mut reader| {
                let mut prefix = [0_u8; 16];
                reader.read(&mut prefix).map(|_| ())
            })
            .unwrap()
            .unwrap();
        }
        eprintln!(
            "[sonante-sqlite-catalog] read-only KIO FUSE integration completed: enumerated_audio_files={} opened_and_checked={} root={}",
            result.files.len(),
            count,
            root.display()
        );
    }

    #[test]
    fn ctime_only_mismatch_is_not_rebaselined_on_non_cifs_filesystems() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root")).unwrap();
        let path = temp.path("root/track.wav");
        fs::write(&path, b"stable content").unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        let mut file = walk(&root).unwrap().files.remove(0);
        file.ctime_ns += 1;
        let descriptor = fs::File::open(path).unwrap();
        if filesystem_magic(&descriptor).unwrap() == CIFS_SUPER_MAGIC {
            return;
        }

        let diagnostic = with_open_file(&root, &file, |_| ())
            .unwrap_err()
            .to_string();
        assert!(diagnostic.contains("changed after filesystem enumeration"));
        assert!(diagnostic.contains("ctime="));
        assert!(diagnostic.contains("filesystem_magic=0x"));
    }

    #[test]
    fn statx_force_sync_and_filesystem_type_are_read_from_the_open_descriptor() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root")).unwrap();
        let path = temp.path("root/track.wav");
        fs::write(&path, b"stable content").unwrap();
        let file = fs::File::open(&path).unwrap();
        let expected = stamp(&file.metadata().unwrap()).unwrap();
        let directory = fs::File::open(temp.path("root")).unwrap();

        assert_eq!(std::mem::size_of::<super::platform::LinuxStatx>(), 256);
        assert_ne!(filesystem_magic(&file).unwrap(), 0);
        assert_ne!(CIFS_SUPER_MAGIC, 0);
        assert_eq!(force_sync_stamp(&file).unwrap(), expected);
        assert_eq!(
            force_sync_named_entry(&directory, std::ffi::OsStr::new("track.wav")).unwrap(),
            (expected, true, false)
        );

        use std::os::unix::fs::symlink;
        symlink(&path, temp.path("root/track-link.wav")).unwrap();
        let (_, is_regular, is_symlink) =
            force_sync_named_entry(&directory, std::ffi::OsStr::new("track-link.wav")).unwrap();
        assert!(!is_regular);
        assert!(is_symlink);
    }

    #[test]
    fn stamp_diagnostic_names_each_changed_identity_attribute_and_timestamp_precision() {
        let expected = (
            8,
            13,
            4096,
            1_700_000_000_123_456_700,
            1_700_000_001_765_432_100,
        );
        let observed = (
            9,
            14,
            8192,
            1_700_000_000_123_456_800,
            1_700_000_001_765_432_101,
        );
        let diagnostic = stamp_mismatch("readable_descriptor_fstat_after", expected, observed);
        assert_eq!(
            diagnostic,
            "readable_descriptor_fstat_after[device=8→9,inode=13→14,size=4096→8192,mtime=1700000000s+123456700ns→1700000000s+123456800ns,ctime=1700000001s+765432100ns→1700000001s+765432101ns]"
        );
    }

    #[test]
    fn bounded_cover_read_accepts_nested_regular_files_and_treats_missing_as_empty() {
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root/artist/album")).unwrap();
        fs::write(
            temp.path("root/artist/album/cover.jpg"),
            b"\xff\xd8\xffsynthetic",
        )
        .unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        assert_eq!(
            read_relative_file(&root, Path::new("artist/album/cover.jpg"), 64).unwrap(),
            Some(b"\xff\xd8\xffsynthetic".to_vec())
        );
        assert_eq!(
            read_relative_file(&root, Path::new("artist/album/missing.png"), 64).unwrap(),
            None
        );
    }

    #[test]
    fn bounded_cover_read_rejects_symlinks_and_oversized_files() {
        use std::os::unix::fs::symlink;
        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root/album")).unwrap();
        fs::create_dir_all(temp.path("outside")).unwrap();
        fs::write(temp.path("outside/cover.jpg"), b"\xff\xd8\xffexternal").unwrap();
        fs::write(temp.path("root/album/large.jpg"), b"0123456789").unwrap();
        symlink(
            temp.path("outside/cover.jpg"),
            temp.path("root/album/cover.jpg"),
        )
        .unwrap();
        symlink(temp.path("outside"), temp.path("root/linked")).unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();

        assert!(read_relative_file(&root, Path::new("album/cover.jpg"), 64)
            .unwrap_err()
            .contains("symlink"));
        assert!(read_relative_file(&root, Path::new("linked/cover.jpg"), 64)
            .unwrap_err()
            .contains("symlink"));
        assert!(read_relative_file(&root, Path::new("album/large.jpg"), 5)
            .unwrap_err()
            .contains("size limit"));
    }

    #[test]
    fn secure_open_rejects_fifo_without_blocking_on_read_open() {
        use std::{ffi::{c_char, CString}, os::unix::ffi::OsStrExt};
        unsafe extern "C" {
            fn mkfifo(path: *const c_char, mode: u32) -> i32;
        }

        let temp = TempDir::new();
        fs::create_dir_all(temp.path("root")).unwrap();
        fs::write(temp.path("root/track.wav"), b"regular file").unwrap();
        let root = fs::canonicalize(temp.path("root")).unwrap();
        let file = walk(&root).unwrap().files.remove(0);
        fs::remove_file(temp.path("root/track.wav")).unwrap();
        let fifo = CString::new(temp.path("root/track.wav").as_os_str().as_bytes()).unwrap();
        let result = unsafe { mkfifo(fifo.as_ptr(), 0o600) };
        assert_eq!(result, 0);

        let result = with_open_file(&root, &file, |_| ());
        assert!(result.unwrap_err().contains("regular file"));
    }
}
