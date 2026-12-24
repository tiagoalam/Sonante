//! Whether a folder of music is there, told without touching it.
//!
//! Any access to a folder under a systemd automount asks for its mount. Without network
//! each of them fails at once, and after five in ten seconds systemd turns the automount
//! off until the next boot. So everything here reads the kernel's table of mounts, and only
//! `admit` asks for a mount: one request at a time and never more often than `PACE`.
use std::path::{Path, PathBuf};

/// At most two requests in the ten seconds that systemd counts.
#[cfg(target_os = "linux")]
const PACE: std::time::Duration = std::time::Duration::from_secs(5);
/// How long one caller waits for a mount that was asked. The mount itself may take longer.
#[cfg(target_os = "linux")]
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

/// A network folder that should be mounted and is not.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Missing { pub mountpoint: PathBuf }

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(target_os = "linux"))]
mod other {
    use super::*;
    pub fn asleep(_: &Path) -> bool { false }
    pub fn admit(_: &Path) -> bool { true }
    pub fn missing(_: &[PathBuf]) -> Vec<Missing> { Vec::new() }
    pub fn quietly<T>(work: impl FnOnce() -> T) -> T { work() }
}
#[cfg(not(target_os = "linux"))]
pub use other::*;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::{cell::Cell, collections::BTreeMap, ffi::OsString, os::unix::ffi::OsStringExt, sync::{Condvar, Mutex}, time::Instant};

    #[derive(Clone, Debug)]
    struct Mount { at: PathBuf, kind: String, source: String }
    /// What fstab or a systemd unit says will be mounted, whether it is or not.
    #[derive(Clone, Debug)]
    struct Planned { at: PathBuf, network: bool }

    #[derive(Clone, Debug, Default)]
    struct Table { mounts: Vec<Mount>, planned: Vec<Planned>, #[cfg(any(test, debug_assertions))] offline: Vec<PathBuf> }

    fn network(kind: &str) -> bool {
        matches!(kind, "nfs" | "nfs4" | "cifs" | "smb3" | "smbfs" | "afs" | "ceph" | "glusterfs" | "davfs" | "9p" | "ncpfs"
            | "fuse.sshfs" | "sshfs" | "fuse.rclone" | "rclone" | "fuse.davfs2" | "fuse.glusterfs" | "fuse.curlftpfs" | "fuse.s3fs" | "fuse.smbnetfs")
    }

    /// Both files write a space as `\040`.
    fn unescape(text: &str) -> PathBuf {
        let bytes = text.as_bytes();
        let (mut out, mut index) = (Vec::with_capacity(bytes.len()), 0);
        while index < bytes.len() {
            let octal = bytes.get(index + 1..index + 4).filter(|digits| bytes[index] == b'\\' && digits.iter().all(|digit| (b'0'..=b'7').contains(digit)));
            match octal {
                Some(digits) => { out.push(digits.iter().fold(0u32, |value, digit| value * 8 + u32::from(digit - b'0')) as u8); index += 4; }
                None => { out.push(bytes[index]); index += 1; }
            }
        }
        PathBuf::from(OsString::from_vec(out))
    }

    fn mounts(text: &str) -> impl Iterator<Item = Mount> + '_ {
        text.lines().filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let mut right = right.split(' ');
            Some(Mount { at: unescape(left.split(' ').nth(4)?), kind: right.next()?.into(), source: right.next().unwrap_or("").into() })
        })
    }

    /// An entry that nobody mounts by itself is not something to wait for.
    fn planned(kind: &str, options: &str) -> Option<bool> {
        let has = |name: &str| options.split(',').any(|option| option.trim() == name);
        if has("noauto") && !has("x-systemd.automount") { return None; }
        Some(network(kind) || has("_netdev"))
    }

    fn fstab(text: &str) -> impl Iterator<Item = Planned> + '_ {
        text.lines().filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            if fields.next()?.starts_with('#') { return None; }
            let (at, kind) = (unescape(fields.next()?), fields.next()?);
            at.is_absolute().then_some(())?;
            Some(Planned { at, network: planned(kind, fields.next().unwrap_or(""))? })
        })
    }

    fn unit(text: &str) -> Option<Planned> {
        let value = |key: &str| text.lines().rev().find_map(|line| line.trim().strip_prefix(key)?.trim_start().strip_prefix('=').map(str::trim));
        let at = PathBuf::from(value("Where")?);
        at.is_absolute().then_some(())?;
        Some(Planned { at, network: planned(value("Type").unwrap_or(""), value("Options").unwrap_or(""))? })
    }

    impl Table {
        fn read(plans: bool) -> Self {
            let mut table = Table { mounts: std::fs::read_to_string("/proc/self/mountinfo").map(|text| mounts(&text).collect()).unwrap_or_default(), ..Self::default() };
            if plans {
                if let Ok(text) = std::fs::read_to_string("/etc/fstab") { table.planned.extend(fstab(&text)); }
                for entry in std::fs::read_dir("/etc/systemd/system").into_iter().flatten().flatten() {
                    if entry.path().extension().is_some_and(|kind| kind == "mount") {
                        if let Some(found) = std::fs::read_to_string(entry.path()).ok().as_deref().and_then(unit) { table.planned.push(found); }
                    }
                }
            }
            #[cfg(any(test, debug_assertions))]
            for pretend in PRETEND.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).iter() {
                table.mounts.extend(mounts(&pretend.mountinfo));
                table.planned.extend(fstab(&pretend.fstab));
                if pretend.offline { table.offline.push(pretend.folder.clone()); }
            }
            table
        }

        /// The mount that answers for this path: the innermost one, and the last one put there.
        fn over(&self, path: &Path) -> Option<&Mount> {
            self.mounts.iter().filter(|mount| path.starts_with(&mount.at)).max_by_key(|mount| mount.at.components().count())
        }
        fn plan(&self, path: &Path) -> Option<&Planned> {
            self.planned.iter().filter(|plan| path.starts_with(&plan.at)).max_by_key(|plan| plan.at.components().count())
        }
        fn asleep(&self, path: &Path) -> Option<&Mount> { self.over(path).filter(|mount| mount.kind == "autofs") }
        /// The automount daemon serves network folders; systemd says so in the plan.
        fn on_network(&self, automount: &Mount) -> bool {
            automount.source != "systemd-1" || self.plan(&automount.at).is_some_and(|plan| plan.at == automount.at && plan.network)
        }

        fn missing(&self, path: &Path) -> Option<Missing> {
            if let Some(automount) = self.asleep(path) {
                return self.on_network(automount).then(|| Missing { mountpoint: automount.at.clone() });
            }
            let plan = self.plan(path).filter(|plan| plan.network)?;
            let mounted = self.over(path).is_some_and(|mount| mount.at.starts_with(&plan.at));
            (!mounted).then(|| Missing { mountpoint: plan.at.clone() })
        }

        /// Follows links as the kernel would, but stops at the first folder that belongs to an
        /// automount or to the network: what is below it is never looked at.
        fn resolve(&self, path: &Path) -> PathBuf {
            let mut rest = path.components().map(|part| part.as_os_str().to_owned()).rev().collect::<Vec<_>>();
            let (mut done, mut links) = (PathBuf::new(), 0);
            while let Some(part) = rest.pop() {
                if part == ".." { done.pop(); continue; }
                if part == "." { continue; }
                let next = done.join(&part);
                let away = self.over(&next).is_some_and(|mount| mount.kind == "autofs" || network(&mount.kind));
                match (!away && links < 40).then(|| std::fs::read_link(&next)) {
                    Some(Ok(target)) => {
                        links += 1;
                        if target.is_absolute() { done = PathBuf::new(); }
                        rest.extend(target.components().map(|part| part.as_os_str().to_owned()).rev());
                    }
                    _ => done = next,
                }
            }
            done
        }
    }

    /// Any address besides the computer's own. Without one a network mount can only fail.
    fn online() -> bool {
        let mut list = std::ptr::null_mut();
        if unsafe { libc::getifaddrs(&mut list) } != 0 { return true; }
        let (mut next, mut found) = (list, false);
        while !next.is_null() && !found {
            let item = unsafe { &*next };
            next = item.ifa_next;
            let flags = item.ifa_flags as libc::c_int;
            if item.ifa_addr.is_null() || flags & libc::IFF_LOOPBACK != 0 || flags & libc::IFF_RUNNING == 0 { continue; }
            found = match i32::from(unsafe { (*item.ifa_addr).sa_family }) {
                libc::AF_INET => true,
                // A link-local address exists before the network answers.
                libc::AF_INET6 => {
                    let address = unsafe { (*item.ifa_addr.cast::<libc::sockaddr_in6>()).sin6_addr.s6_addr };
                    !(address[0] == 0xfe && address[1] & 0xc0 == 0x80)
                }
                _ => false,
            };
        }
        unsafe { libc::freeifaddrs(list) };
        found
    }

    thread_local!(static QUIET: Cell<bool> = const { Cell::new(false) });
    /// Inside `work` nothing of this crate asks for a mount: a folder that sleeps is away.
    pub fn quietly<T>(work: impl FnOnce() -> T) -> T {
        struct Back(bool);
        impl Drop for Back { fn drop(&mut self) { QUIET.with(|quiet| quiet.set(self.0)); } }
        let _back = Back(QUIET.with(|quiet| quiet.replace(true)));
        work()
    }

    /// The folder is under an automount that is not mounted now: touching it would ask for the mount.
    pub fn asleep(path: &Path) -> bool {
        let table = Table::read(false);
        table.asleep(&table.resolve(path)).is_some()
    }

    /// The network folders of this list that are not mounted, each once. Local disks never appear.
    pub fn missing(paths: &[PathBuf]) -> Vec<Missing> {
        let table = Table::read(true);
        paths.iter().filter_map(|path| table.missing(&table.resolve(path))).collect::<std::collections::BTreeSet<_>>().into_iter().collect()
    }

    struct Asked { started: Instant, answer: Option<(Instant, bool)> }
    static ASKED: Mutex<BTreeMap<PathBuf, Asked>> = Mutex::new(BTreeMap::new());
    static ANSWERED: Condvar = Condvar::new();

    /// To be asked before the first access to a folder of music. `false`: it is not there, and
    /// touching it now would only bring systemd closer to giving up.
    pub fn admit(path: &Path) -> bool {
        let table = Table::read(false);
        let folder = table.resolve(path);
        let Some(automount) = table.asleep(&folder).map(|mount| mount.at.clone()) else { return true };
        if QUIET.with(Cell::get) { return false; }
        let plans = Table::read(true);
        let on_network = plans.asleep(&folder).is_none_or(|mount| plans.on_network(mount));
        #[cfg(any(test, debug_assertions))]
        if plans.offline.contains(&automount) { return false; }
        if on_network && !online() { return false; }
        // Another caller may have mounted it while this one read the tables.
        ask(automount, folder.clone()) || !asleep(&folder)
    }

    fn ask(automount: PathBuf, folder: PathBuf) -> bool {
        let mut asked = ASKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            match asked.get(&automount) {
                Some(Asked { answer: Some((at, mounted)), .. }) if at.elapsed() < PACE => return *mounted,
                Some(Asked { started, answer: None }) => {
                    let left = PATIENCE.saturating_sub(started.elapsed());
                    if left.is_zero() { return false; }
                    asked = ANSWERED.wait_timeout(asked, left).unwrap_or_else(|poisoned| poisoned.into_inner()).0;
                }
                _ => {
                    asked.insert(automount.clone(), Asked { started: Instant::now(), answer: None });
                    let (at, to) = (automount.clone(), folder.clone());
                    // The kernel may hold this thread for as long as the server does not answer.
                    let started = std::thread::Builder::new().name("sonante-mount".into()).spawn(move || {
                        let mounted = std::fs::read_dir(&to).is_ok();
                        answer(&at, mounted);
                    });
                    if started.is_err() { asked.remove(&automount); return false; }
                }
            }
        }
    }

    fn answer(automount: &Path, mounted: bool) {
        let mut asked = ASKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(asked) = asked.get_mut(automount) { asked.answer = Some((Instant::now(), mounted)); }
        ANSWERED.notify_all();
    }

    #[cfg(any(test, debug_assertions))]
    struct Pretend { folder: PathBuf, mountinfo: String, fstab: String, offline: bool }
    #[cfg(any(test, debug_assertions))]
    static PRETEND: Mutex<Vec<Pretend>> = Mutex::new(Vec::new());
    /// For tests, never in a release: this ordinary folder is a sleeping NFS automount until the
    /// value is dropped.
    #[cfg(any(test, debug_assertions))]
    #[doc(hidden)]
    pub struct SleepingFolder(PathBuf);
    #[cfg(any(test, debug_assertions))]
    impl SleepingFolder {
        #[doc(hidden)]
        pub fn new(folder: &Path, offline: bool) -> Self {
            let at = folder.to_str().expect("a plain test path");
            PRETEND.lock().unwrap().push(Pretend { folder: folder.into(), offline,
                mountinfo: format!("1 1 0:1 / {at} rw - autofs systemd-1 rw"), fstab: format!("server:/x {at} nfs _netdev,x-systemd.automount 0 0") });
            Self(folder.into())
        }
    }
    #[cfg(any(test, debug_assertions))]
    impl Drop for SleepingFolder {
        fn drop(&mut self) { PRETEND.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).retain(|pretend| pretend.folder != self.0); }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const ORANGE: &str = "\
22 1 259:1 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p1 rw
48 22 0:42 / /mnt/nas rw,relatime shared:20 - autofs systemd-1 rw,fd=56,direct
";
        const MOUNTED: &str = "90 48 0:63 / /mnt/nas rw,relatime shared:50 - nfs server:/nfs/Media rw\n";
        const FSTAB: &str = "\
# a comment
UUID=1 / ext4 defaults 0 1
server:/nfs/Media /mnt/nas nfs rw,hard,_netdev,nofail,x-systemd.automount,nfsvers=3 0 0
server:/plain /mnt/plain nfs defaults,nofail 0 0
server:/hand /mnt/hand nfs noauto,user 0 0
UUID=2 /mnt/usb ext4 nofail,x-systemd.automount 0 0
//server/share /mnt/with\\040space cifs credentials=/x 0 0
";
        fn table(mountinfo: &str) -> Table {
            Table { mounts: mounts(mountinfo).collect(), planned: fstab(FSTAB).collect(), ..Table::default() }
        }
        fn away(table: &Table, path: &str) -> Option<String> {
            table.missing(Path::new(path)).map(|missing| missing.mountpoint.to_str().unwrap().to_owned())
        }

        #[test]
        fn only_network_folders_that_will_be_mounted_are_missing() {
            let boot = table(ORANGE);
            assert!(boot.asleep(Path::new("/mnt/nas/Music/Jazz")).is_some());
            assert_eq!(away(&boot, "/mnt/nas/Music/Jazz").as_deref(), Some("/mnt/nas"));
            assert_eq!(away(&boot, "/mnt/plain/Music").as_deref(), Some("/mnt/plain"), "an empty mount point");
            assert_eq!(away(&boot, "/mnt/with space/Music").as_deref(), Some("/mnt/with space"));
            for local in ["/home/me/Music", "/mnt/usb/Music", "/mnt/hand/Music", "/mnt/nas-other", "/gone"] {
                assert_eq!(away(&boot, local), None, "{local}");
            }
            let mounted = table(&format!("{ORANGE}{MOUNTED}"));
            assert!(mounted.asleep(Path::new("/mnt/nas/Music")).is_none());
            assert_eq!(away(&mounted, "/mnt/nas/Music"), None, "a folder that was deleted there is not waited for either");
        }

        #[test]
        fn an_automount_of_a_local_disk_is_touched_with_care_but_never_waited_for() {
            let usb = table("30 1 0:40 / /mnt/usb rw - autofs systemd-1 rw\n");
            assert!(usb.asleep(Path::new("/mnt/usb/Music")).is_some());
            assert_eq!(away(&usb, "/mnt/usb/Music"), None);
            let daemon = table("30 1 0:40 / /net rw - autofs /etc/auto.net rw\n");
            assert_eq!(away(&daemon, "/net/server/music").as_deref(), Some("/net"));
            // The automount that systemd gave up on is gone from the table; the plan still tells it.
            assert_eq!(away(&table("22 1 259:1 / / rw - ext4 /dev/x rw\n"), "/mnt/nas/Music").as_deref(), Some("/mnt/nas"));
        }

        #[test]
        fn a_mount_unit_tells_the_same_as_a_line_of_fstab() {
            let found = unit("[Mount]\nWhat=server:/x\nWhere=/mnt/unit\nType=nfs4\n").unwrap();
            assert!(found.network && found.at == Path::new("/mnt/unit"));
            assert!(!unit("[Mount]\nWhat=/dev/sdb1\nWhere = /mnt/disk\nType=ext4\n").unwrap().network);
            assert!(unit("[Unit]\nDescription=x\n").is_none());
        }

        #[test]
        fn a_link_to_a_sleeping_folder_is_followed_without_waking_it() {
            let home = tempfile();
            let folder = home.join("nas");
            std::fs::create_dir(&folder).unwrap();
            std::os::unix::fs::symlink("nas/Music", home.join("Music")).unwrap();
            assert!(!asleep(&home.join("Music")));
            let _sleeping = SleepingFolder::new(&folder, true);
            assert!(asleep(&home.join("Music")) && asleep(&folder) && !asleep(&home));
            assert!(!admit(&home.join("Music/Album")));
            assert_eq!(missing(&[home.join("Music"), folder.clone(), home.clone()]), [Missing { mountpoint: folder }]);
            std::fs::remove_dir_all(home).unwrap();
        }

        #[test]
        fn many_readers_make_one_request_and_a_quiet_one_makes_none() {
            let home = tempfile();
            let folder = home.join("nas");
            std::fs::create_dir(&folder).unwrap();
            let _sleeping = SleepingFolder::new(&folder, false);
            ASKED.lock().unwrap().insert(folder.clone(), Asked { started: Instant::now(), answer: Some((Instant::now(), false)) });
            assert!((0..100).all(|_| !admit(&folder.join("Music"))), "a refusal holds for the whole pace");
            ASKED.lock().unwrap().remove(&folder);
            assert!(quietly(|| !admit(&folder)) && ASKED.lock().unwrap().get(&folder).is_none());
            // Seen as asleep in the table, but it opened: the folder is there.
            if online() { assert!(admit(&folder) && ASKED.lock().unwrap().get(&folder).unwrap().answer.unwrap().1); }
            std::fs::remove_dir_all(home).unwrap();
        }

        fn tempfile() -> PathBuf {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let path = std::fs::canonicalize(std::env::temp_dir()).unwrap()
                .join(format!("sonante-mounts-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            std::fs::create_dir(&path).unwrap();
            path
        }
    }
}
