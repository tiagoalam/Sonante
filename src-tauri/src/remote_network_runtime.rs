//! Linux inventory, narrow listener binding, and event-driven network refresh
//! for the Remote HTTP service. Public IPv4 and link-local IPv4 stay disabled.

#[cfg(test)]
use crate::remote_network_policy::RouteKind;
use crate::remote_network_policy::{
    self as policy, AccessPolicy, BridgeUplink, EligibilityReason, InterfaceIdentity,
    InterfaceKind, InterfaceSnapshot, Ipv4AddressClass, Ipv4Assignment, Ipv4Prefix, Ipv4Route,
    NetworkSnapshot, OperationalState,
};
use std::{
    collections::HashSet,
    ffi::{CStr, CString},
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpListener},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    thread,
    time::Duration,
};

static NEXT_NETWORK_GENERATION: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_generation() -> u64 {
    NEXT_NETWORK_GENERATION.fetch_add(1, Ordering::AcqRel)
}

pub(crate) struct BoundListener {
    pub(crate) listener: TcpListener,
    pub(crate) interface: InterfaceIdentity,
    pub(crate) address: Ipv4Addr,
}

fn no_address() -> io::Error {
    io::Error::new(io::ErrorKind::AddrNotAvailable, "no eligible private or loopback IPv4 address")
}

/// Owns the advertisement on its own thread: withdrawing one takes up to 2 s,
/// which the listeners must not wait for.
struct Discovery {
    addresses: Vec<Ipv4Addr>,
    equipment: crate::remote::Equipment,
    sender: Option<mpsc::Sender<(Vec<Ipv4Addr>, crate::remote::Equipment)>>,
    join: Option<thread::JoinHandle<()>>,
}

impl Discovery {
    fn start(port: u16, instance_id: String, equipment: crate::remote::Equipment) -> Option<Self> {
        let (sender, wanted) = mpsc::channel::<(Vec<Ipv4Addr>, crate::remote::Equipment)>();
        let join = thread::Builder::new()
            .name("sonante-remote-advertise".into())
            .spawn(move || {
                use crate::remote_discovery::Advertiser;
                let mut current: Option<(Advertiser, Vec<Ipv4Addr>)> = None;
                while let Ok(mut next) = wanted.recv() {
                    while let Ok(later) = wanted.try_recv() {
                        next = later;
                    }
                    let (addresses, equipment) = next;
                    match &current {
                        Some((advertiser, shown)) if *shown == addresses => {
                            if advertiser.update(port, &instance_id, &addresses, &equipment).is_err() {
                                eprintln!("[Remote] discovery_identity=unavailable");
                            }
                        }
                        _ => {
                            if let Some((old, _)) = current.take() {
                                old.shutdown();
                            }
                            if !addresses.is_empty() {
                                current = Advertiser::start(port, &instance_id, addresses.clone(), &equipment)
                                    .ok()
                                    .map(|advertiser| (advertiser, addresses));
                            }
                        }
                    }
                }
            })
            .ok()?;
        Some(Self { addresses: Vec::new(), equipment, sender: Some(sender), join: Some(join) })
    }

    fn publish(&self) {
        if let Some(sender) = &self.sender {
            let _ = sender.send((self.addresses.clone(), self.equipment.clone()));
        }
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        drop(self.sender.take());
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// The network as just read, and where the Remote should listen in it.
#[derive(Clone)]
pub(crate) struct Reading {
    pub(crate) snapshot: NetworkSnapshot,
    pub(crate) targets: Vec<(InterfaceIdentity, Ipv4Addr)>,
}

/// What a new reading means for what is being served.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Change {
    /// Nothing differs: the notification was about something else.
    Same,
    /// Something differs, but not where the Remote listens.
    Access,
    Listeners,
}

pub(crate) fn read_network(generation: u64) -> io::Result<Reading> {
    let mut attempt = 0;
    let snapshot = loop {
        match linux_snapshot(generation) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock && attempt < 2 => {
                attempt += 1;
                thread::sleep(Duration::from_millis(30));
            }
            result => break result?,
        }
    };
    let targets = eligible_bind_addresses(&snapshot);
    Ok(Reading { snapshot, targets })
}

pub(crate) struct Bindings {
    pub(crate) snapshot: NetworkSnapshot,
    pub(crate) generation: u64,
    pub(crate) listeners: Vec<BoundListener>,
    pub(crate) addresses: Vec<Ipv4Addr>,
    instance_id: String,
    discovery: Option<Discovery>,
}

impl Bindings {
    pub(crate) fn build(
        port: u16,
        instance_id: &str,
        advertise: bool,
        equipment: &crate::remote::Equipment,
        generation: u64,
    ) -> io::Result<Self> {
        let Reading { snapshot, targets } = read_network(generation)?;
        if targets.is_empty() {
            return Err(no_address());
        }
        // Bind every selected address before publishing any listener. A port
        // conflict or stale address fails this generation closed.
        let mut listeners = Vec::with_capacity(targets.len());
        for (interface, address) in targets {
            let listener = bind_listener(SocketAddrV4::new(address, port))?;
            listeners.push(BoundListener { listener, interface, address });
        }
        let mut bindings = Self {
            snapshot,
            generation,
            addresses: listeners.iter().map(|binding| binding.address).collect(),
            listeners,
            instance_id: instance_id.to_owned(),
            discovery: None,
        };
        bindings.advertise(port, advertise, equipment);
        Ok(bindings)
    }

    fn lan_addresses(&self) -> Vec<Ipv4Addr> {
        self.addresses.iter().copied().filter(|address| !address.is_loopback()).collect()
    }

    fn advertise(&mut self, port: u16, advertise: bool, equipment: &crate::remote::Equipment) {
        let addresses = self.lan_addresses();
        if self.discovery.is_none() && advertise && !addresses.is_empty() {
            self.discovery = Discovery::start(port, self.instance_id.clone(), equipment.clone());
        }
        if let Some(discovery) = &mut self.discovery {
            discovery.addresses = addresses;
            discovery.equipment = equipment.clone();
            discovery.publish();
        }
    }

    pub(crate) fn refresh_equipment(&mut self, equipment: &crate::remote::Equipment) {
        if let Some(discovery) = &mut self.discovery {
            discovery.equipment = equipment.clone();
            discovery.publish();
        }
    }

    fn listens_on(&self, interface: &InterfaceIdentity, address: Ipv4Addr) -> bool {
        self.listeners.iter().any(|b| &b.interface == interface && b.address == address)
    }

    pub(crate) fn compare(&self, reading: &Reading) -> Change {
        if self.listeners.len() != reading.targets.len()
            || !reading.targets.iter().all(|(i, a)| self.listens_on(i, *a))
            || self.affects_listeners(reading)
        {
            Change::Listeners
        } else if self.snapshot.interfaces() != reading.snapshot.interfaces() {
            Change::Access
        } else {
            Change::Same
        }
    }

    /// Whether a request admitted before this reading could be refused after it: a
    /// listener goes away, an address in use changes its network, or a route starts
    /// rejecting. Those requests must then be given up.
    pub(crate) fn affects_listeners(&self, reading: &Reading) -> bool {
        fn rejects(snapshot: &NetworkSnapshot) -> HashSet<policy::Ipv4Route> {
            snapshot
                .interfaces()
                .iter()
                .flat_map(|i| i.routes())
                .filter(|r| r.kind() == policy::RouteKind::Reject)
                .copied()
                .collect()
        }
        self.listeners.iter().any(|binding| {
            let find = |snapshot: &NetworkSnapshot| {
                snapshot
                    .interfaces()
                    .iter()
                    .find(|i| i.identity() == &binding.interface)
                    .map(|i| (i.state(), i.addresses().to_vec()))
            };
            !reading.targets.iter().any(|(i, a)| i == &binding.interface && *a == binding.address)
                || find(&self.snapshot) != find(&reading.snapshot)
        }) || !rejects(&reading.snapshot).is_subset(&rejects(&self.snapshot))
    }

    /// Takes the new view for the access rule without touching the listeners.
    pub(crate) fn adopt(&mut self, snapshot: &NetworkSnapshot) {
        self.snapshot = snapshot.at_generation(self.generation);
    }

    /// Closes what is no longer wanted, keeps what still is and opens what is new.
    /// An address that cannot be opened leaves the others served and is reported.
    pub(crate) fn rebind(
        &mut self,
        reading: Reading,
        port: u16,
        advertise: bool,
        equipment: &crate::remote::Equipment,
        generation: u64,
    ) -> io::Result<()> {
        self.generation = generation;
        self.adopt(&reading.snapshot);
        self.listeners.retain(|b| {
            reading.targets.iter().any(|(i, a)| i == &b.interface && *a == b.address)
        });
        let mut problem = reading.targets.is_empty().then(no_address);
        for (interface, address) in reading.targets {
            if self.listens_on(&interface, address) {
                continue;
            }
            match bind_listener(SocketAddrV4::new(address, port)) {
                Ok(listener) => self.listeners.push(BoundListener { listener, interface, address }),
                Err(error) => problem = Some(error),
            }
        }
        self.addresses = self.listeners.iter().map(|binding| binding.address).collect();
        self.advertise(port, advertise, equipment);
        problem.map_or(Ok(()), Err)
    }

    /// Stops serving. The advertisement is withdrawn without being waited for.
    pub(crate) fn close(&mut self) {
        self.listeners.clear();
        self.addresses.clear();
        if let Some(discovery) = &mut self.discovery {
            discovery.addresses.clear();
            discovery.publish();
        }
    }

    #[cfg(test)]
    pub(crate) fn loopback_fixture(port: u16, generation: u64) -> io::Result<Self> {
        let interface = InterfaceIdentity::new(1, "lo")
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid fixture interface"))?;
        let address = Ipv4Addr::LOCALHOST;
        let prefix = Ipv4Prefix::new(8)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid fixture prefix"))?;
        let assignment = Ipv4Assignment::new(address, prefix);
        let route = Ipv4Route::directly_connected(prefix.network(address), prefix, 0)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid fixture route"))?;
        let iface = InterfaceSnapshot::new(
            interface.clone(),
            InterfaceKind::Loopback,
            OperationalState::Up,
            BridgeUplink::Absent,
            vec![assignment],
            vec![route],
        )
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid fixture snapshot"))?;
        let snapshot = NetworkSnapshot::new(generation, vec![iface])
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid fixture snapshot"))?;
        let listener = bind_listener(SocketAddrV4::new(address, port))?;
        let bound_address = match listener.local_addr()?.ip() {
            std::net::IpAddr::V4(value) => value,
            std::net::IpAddr::V6(_) => unreachable!(),
        };
        Ok(Self {
            snapshot,
            generation,
            listeners: vec![BoundListener {
                listener,
                interface,
                address: bound_address,
            }],
            addresses: vec![bound_address],
            instance_id: String::new(),
            discovery: None,
        })
    }
}

fn eligible_bind_addresses(snapshot: &NetworkSnapshot) -> Vec<(InterfaceIdentity, Ipv4Addr)> {
    let evaluation = policy::evaluate(snapshot, &AccessPolicy::automatic_local_only());
    let mut candidates: Vec<_> = evaluation
        .decisions()
        .iter()
        .filter_map(|decision| {
            let address = decision.address()?;
            match decision.reason() {
                EligibilityReason::LocalNetworkCandidate
                    if decision.address_class() == Some(Ipv4AddressClass::Private) =>
                {
                    Some((decision.interface().clone(), address))
                }
                EligibilityReason::LoopbackFallback if address == Ipv4Addr::LOCALHOST => {
                    Some((decision.interface().clone(), address))
                }
                // Link-local needs an ingress-interface guarantee that the
                // unprivileged TCP listener does not provide. Public and
                // special-use ranges are never activated here.
                _ => None,
            }
        })
        .collect();
    if candidates.iter().any(|(_, address)| address.is_private()) {
        candidates.retain(|(_, address)| address.is_private());
    } else {
        candidates.retain(|(_, address)| *address == Ipv4Addr::LOCALHOST);
    }
    candidates.sort_by_key(|(identity, address)| (identity.index(), *address));
    candidates.dedup_by(|left, right| left.1 == right.1);
    candidates
}

fn bind_listener(address: SocketAddrV4) -> io::Result<TcpListener> {
    let socket = socket2::Socket::new(
        socket2::Domain::IPV4,
        socket2::Type::STREAM,
        Some(socket2::Protocol::TCP),
    )?;
    // Reuse only after the prior listener is closed, allowing a network
    // generation to rebind despite accepted sockets in TIME_WAIT. No
    // SO_REUSEPORT is enabled, so a second active process cannot share binds.
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddrV4::new(*address.ip(), address.port()).into())?;
    socket.listen(128)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

pub(crate) struct NetworkMonitor {
    events: Receiver<()>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
    #[cfg(test)]
    _test_keepalive: Option<SyncSender<()>>,
}

impl NetworkMonitor {
    pub(crate) fn start(stop: Arc<AtomicBool>) -> io::Result<Self> {
        let (events, join) = Self::watch(&stop)?;
        Ok(Self {
            events,
            stop,
            join: Some(join),
            #[cfg(test)]
            _test_keepalive: None,
        })
    }

    fn watch(stop: &Arc<AtomicBool>) -> io::Result<(Receiver<()>, thread::JoinHandle<()>)> {
        let fd = route_socket()?;
        let (tx, events) = mpsc::sync_channel(1);
        let watcher_stop = stop.clone();
        let join = thread::Builder::new()
            .name("sonante-remote-network".into())
            .spawn(move || watch_route_socket(fd, watcher_stop, tx))?;
        Ok((events, join))
    }

    /// Replaces a watcher that ended by itself. The server keeps running meanwhile.
    pub(crate) fn restart(&mut self) -> io::Result<()> {
        let (events, join) = Self::watch(&self.stop)?;
        self.events = events;
        if let Some(ended) = self.join.replace(join) {
            let _ = ended.join();
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn idle_for_test(stop: Arc<AtomicBool>) -> Self {
        Self::with_sender_for_test(stop).0
    }

    /// The returned sender stands for the kernel: a message is a change, dropping both ends the watcher.
    #[cfg(test)]
    pub(crate) fn with_sender_for_test(stop: Arc<AtomicBool>) -> (Self, SyncSender<()>) {
        let (sender, events) = mpsc::sync_channel(1);
        let monitor = Self { events, stop, join: None, _test_keepalive: Some(sender.clone()) };
        (monitor, sender)
    }

    #[cfg(test)]
    pub(crate) fn ended_for_test(stop: Arc<AtomicBool>) -> Self {
        let (mut monitor, _) = Self::with_sender_for_test(stop);
        monitor._test_keepalive = None;
        monitor
    }

    pub(crate) fn changed(&self) -> Option<bool> {
        match self.events.try_recv() {
            Ok(()) => {
                while self.events.try_recv().is_ok() {}
                Some(true)
            }
            Err(mpsc::TryRecvError::Empty) => Some(false),
            Err(mpsc::TryRecvError::Disconnected) => None,
        }
    }
}

impl Drop for NetworkMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn route_socket() -> io::Result<OwnedFd> {
    let raw = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::NETLINK_ROUTE,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    address.nl_family = libc::AF_NETLINK as u16;
    // RTMGRP_LINK | RTMGRP_IPV4_IFADDR | RTMGRP_IPV4_ROUTE
    address.nl_groups = 0x0000_0051;
    let result = unsafe {
        libc::bind(
            fd.as_raw_fd(),
            (&address as *const libc::sockaddr_nl).cast(),
            std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(fd)
}

fn watch_route_socket(fd: OwnedFd, stop: Arc<AtomicBool>, events: SyncSender<()>) {
    let mut buffer = [0_u8; 65_536];
    while !stop.load(Ordering::Acquire) {
        let mut pollfd = libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let result = unsafe { libc::poll(&mut pollfd, 1, 250) };
        if result < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if result == 0 {
            continue;
        }
        if pollfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            break;
        }
        if pollfd.revents & libc::POLLIN == 0 {
            continue;
        }
        let received = unsafe {
            libc::recv(
                fd.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                libc::MSG_DONTWAIT,
            )
        };
        if received > 0 {
            match events.try_send(()) {
                Ok(()) | Err(mpsc::TrySendError::Full(())) => {}
                Err(mpsc::TrySendError::Disconnected(())) => break,
            }
        } else if received < 0 {
            let error = io::Error::last_os_error();
            if !matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) {
                // Includes ENOBUFS: the listener must rebuild from a fresh
                // snapshot because the kernel may have dropped notifications.
                if !queue_snapshot_refresh(&events) {
                    break;
                }
            }
        }
    }
}

fn queue_snapshot_refresh(events: &SyncSender<()>) -> bool {
    match events.try_send(()) {
        Ok(()) | Err(mpsc::TrySendError::Full(())) => true,
        Err(mpsc::TrySendError::Disconnected(())) => false,
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct RouteRecord {
    interface: usize,
    route: Ipv4Route,
}

fn route_records(table: &str, interfaces: &[String]) -> Result<Vec<RouteRecord>, ()> {
    let mut records = HashSet::new();
    for line in table.lines().skip(1) {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.len() < 8 {
            return Err(());
        }
        let Some(index) = interfaces.iter().position(|name| name == fields[0]) else {
            continue;
        };
        let destination = parse_proc_ipv4(fields[1]).ok_or(())?;
        let flags = u32::from_str_radix(fields[3], 16).map_err(|_| ())?;
        let metric = fields[6].parse::<u32>().map_err(|_| ())?;
        let mask = parse_proc_ipv4(fields[7]).ok_or(())?;
        let prefix = mask_prefix(mask).ok_or(())?;
        let route = if flags & 0x0200 != 0 {
            Ipv4Route::reject(destination, prefix, metric).map_err(|_| ())?
        } else if flags & 0x0001 == 0 {
            continue;
        } else if prefix.bits() == 0 {
            Ipv4Route::default(metric)
        } else if flags & 0x0002 != 0 {
            continue;
        } else {
            Ipv4Route::directly_connected(destination, prefix, metric).map_err(|_| ())?
        };
        records.insert(RouteRecord {
            interface: index,
            route,
        });
    }
    let mut records = records.into_iter().collect::<Vec<_>>();
    records.sort_by_key(|record| {
        (
            record.interface,
            record.route.kind() as u8,
            record.route.destination(),
            record.route.prefix().bits(),
            record.route.metric(),
        )
    });
    // Linux can report the same on-link prefix on the same interface
    // at multiple metrics. Keep its preferred record. Evidence from other
    // interfaces and all reject routes still reaches the safety policy.
    records.dedup_by(|next, previous| {
        next.route.kind() == policy::RouteKind::DirectlyConnected
            && previous.route.kind() == policy::RouteKind::DirectlyConnected
            && next.interface == previous.interface
            && next.route.destination() == previous.route.destination()
            && next.route.prefix() == previous.route.prefix()
    });
    Ok(records)
}

fn parse_proc_ipv4(value: &str) -> Option<Ipv4Addr> {
    let raw = u32::from_str_radix(value, 16).ok()?;
    let bytes = if cfg!(target_endian = "little") {
        raw.to_le_bytes()
    } else {
        raw.to_be_bytes()
    };
    Some(Ipv4Addr::from(bytes))
}

fn mask_prefix(mask: Ipv4Addr) -> Option<Ipv4Prefix> {
    let bits = u32::from(mask);
    let inverse = !bits;
    if inverse & inverse.wrapping_add(1) != 0 {
        return None;
    }
    Ipv4Prefix::new(bits.count_ones() as u8).ok()
}

#[derive(Clone, Default)]
struct InterfaceData {
    addresses: HashSet<Ipv4Assignment>,
}

fn linux_snapshot(generation: u64) -> io::Result<NetworkSnapshot> {
    let route_table = std::fs::read_to_string("/proc/net/route")?;
    let sysfs = Path::new("/sys/class/net");
    let names = interface_names(sysfs)?;
    let routes = route_records(&route_table, &names)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid IPv4 route table"))?;
    let mut data = vec![InterfaceData::default(); names.len()];
    let mut head = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut item = head;
    let mut error = None;
    while !item.is_null() {
        unsafe {
            let current = &*item;
            if !current.ifa_addr.is_null()
                && !current.ifa_netmask.is_null()
                && !current.ifa_name.is_null()
                && (*current.ifa_addr).sa_family as i32 == libc::AF_INET
                && (*current.ifa_netmask).sa_family as i32 == libc::AF_INET
            {
                let name = match CStr::from_ptr(current.ifa_name).to_str() {
                    Ok(name) if safe_name(name) => name,
                    _ => {
                        item = current.ifa_next;
                        continue;
                    }
                };
                if let Some(index) = names.iter().position(|known| known == name) {
                    let address = &*(current.ifa_addr as *const libc::sockaddr_in);
                    let netmask = &*(current.ifa_netmask as *const libc::sockaddr_in);
                    let ip = Ipv4Addr::from(address.sin_addr.s_addr.to_ne_bytes());
                    let mask = Ipv4Addr::from(netmask.sin_addr.s_addr.to_ne_bytes());
                    match mask_prefix(mask) {
                        Some(prefix) => {
                            data[index]
                                .addresses
                                .insert(Ipv4Assignment::new(ip, prefix));
                        }
                        None => {
                            error = Some(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "non-contiguous interface netmask",
                            ))
                        }
                    }
                }
            }
            item = current.ifa_next;
        }
    }
    unsafe { libc::freeifaddrs(head) };
    if let Some(error) = error {
        return Err(error);
    }

    let mut interfaces = Vec::with_capacity(names.len());
    for (index, name) in names.iter().enumerate() {
        let c_name = CString::new(name.as_str())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid interface name"))?;
        let if_index = unsafe { libc::if_nametoindex(c_name.as_ptr()) };
        if if_index == 0 {
            return Err(io::Error::last_os_error());
        }
        let root = sysfs.join(name);
        let kind = interface_kind(&root, name);
        let state = operational_state(&root, kind);
        let bridge_uplink = if kind == InterfaceKind::Bridge {
            if has_physical_uplink(sysfs, name, 4) {
                BridgeUplink::VerifiedPhysical
            } else {
                BridgeUplink::Unknown
            }
        } else {
            BridgeUplink::Absent
        };
        let mut interface_routes = routes
            .iter()
            .filter(|route| route.interface == index)
            .map(|record| record.route)
            .collect::<Vec<_>>();
        interface_routes.sort_by_key(|route| {
            (
                route.kind() as u8,
                route.destination(),
                route.prefix().bits(),
                route.metric(),
            )
        });
        let snapshot = InterfaceSnapshot::new(
            InterfaceIdentity::new(if_index, name).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid interface identity")
            })?,
            kind,
            state,
            bridge_uplink,
            {
                let mut addresses = data[index].addresses.iter().copied().collect::<Vec<_>>();
                addresses
                    .sort_by_key(|assignment| (assignment.address(), assignment.prefix().bits()));
                addresses
            },
            interface_routes,
        )
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "inconsistent interface snapshot",
            )
        })?;
        interfaces.push(snapshot);
    }
    let current_routes = std::fs::read_to_string("/proc/net/route")?;
    let current_names = interface_names(sysfs)?;
    if current_routes != route_table || current_names != names {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "network changed while building snapshot",
        ));
    }
    NetworkSnapshot::new(generation, interfaces)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "inconsistent network snapshot"))
}

pub(crate) fn public_address_detected() -> Option<bool> {
    linux_snapshot(0)
        .ok()
        .map(|snapshot| snapshot.has_public_ipv4_address())
}

fn interface_names(root: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let name = entry?
            .file_name()
            .into_string()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 interface name"))?;
        if safe_name(&name) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() < libc::IFNAMSIZ
        && !name.contains('/')
        && !name.chars().any(char::is_control)
}

fn interface_kind(path: &Path, name: &str) -> InterfaceKind {
    if name == "lo" || std::fs::read_to_string(path.join("type")).ok().as_deref() == Some("772\n") {
        InterfaceKind::Loopback
    } else if path.join("bridge").is_dir() {
        InterfaceKind::Bridge
    } else if path.join("wireless").is_dir() {
        InterfaceKind::Wifi
    } else if path.join("device").exists() {
        InterfaceKind::Ethernet
    } else if path.join("tun_flags").exists()
        || [
            "virbr",
            "docker",
            "veth",
            "vboxnet",
            "br-",
            "podman",
            "cni",
            "tailscale",
            "wg",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
    {
        InterfaceKind::Virtual
    } else {
        InterfaceKind::Other
    }
}

fn operational_state(path: &Path, kind: InterfaceKind) -> OperationalState {
    if kind == InterfaceKind::Loopback {
        return OperationalState::Up;
    }
    match std::fs::read_to_string(path.join("operstate"))
        .ok()
        .as_deref()
        .map(str::trim)
    {
        Some("up") => OperationalState::Up,
        Some("down" | "lowerlayerdown" | "notpresent" | "testing" | "dormant") => {
            OperationalState::Down
        }
        _ => OperationalState::Unknown,
    }
}

fn has_physical_uplink(root: &Path, name: &str, remaining: u8) -> bool {
    if remaining == 0 || !safe_name(name) {
        return false;
    }
    let path = root.join(name);
    if path.join("device").exists() {
        return true;
    }
    for entry in std::fs::read_dir(&path).into_iter().flatten().flatten() {
        if let Some(lower) = entry
            .file_name()
            .to_str()
            .and_then(|value| value.strip_prefix("lower_"))
        {
            if has_physical_uplink(root, lower, remaining - 1) {
                return true;
            }
        }
    }
    for entry in std::fs::read_dir(path.join("brif"))
        .into_iter()
        .flatten()
        .flatten()
    {
        if let Some(port) = entry.file_name().to_str() {
            if has_physical_uplink(root, port, remaining - 1) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interface(
        index: u32,
        name: &str,
        kind: InterfaceKind,
        address: &str,
        prefix_bits: u8,
    ) -> InterfaceSnapshot {
        let identity = InterfaceIdentity::new(index, name).unwrap();
        let address = address.parse::<Ipv4Addr>().unwrap();
        let prefix = Ipv4Prefix::new(prefix_bits).unwrap();
        let assignment = Ipv4Assignment::new(address, prefix);
        let route = Ipv4Route::directly_connected(prefix.network(address), prefix, 100).unwrap();
        InterfaceSnapshot::new(
            identity,
            kind,
            OperationalState::Up,
            if kind == InterfaceKind::Bridge {
                BridgeUplink::VerifiedPhysical
            } else {
                BridgeUplink::Absent
            },
            vec![assignment],
            vec![route],
        )
        .unwrap()
    }

    fn snapshot(interfaces: Vec<InterfaceSnapshot>) -> NetworkSnapshot {
        NetworkSnapshot::new(9, interfaces).unwrap()
    }

    #[test]
    fn parses_linux_little_endian_ipv4_routes_by_interface_and_kind() {
        let names = vec!["eth0".to_owned(), "lo".to_owned()];
        let table = "Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT\n\
eth0 000AA8C0 00000000 0001 0 0 100 00FFFFFF 0 0 0\n\
eth0 00000000 010AA8C0 0003 0 0 600 00000000 0 0 0\n\
lo 0000007F 00000000 0001 0 0 0 000000FF 0 0 0\n";
        let routes = route_records(table, &names).unwrap();
        assert_eq!(routes.len(), 3);
        assert!(routes.iter().any(|entry| {
            entry.interface == 0
                && entry.route.kind() == RouteKind::DirectlyConnected
                && entry.route.destination() == Ipv4Addr::new(192, 168, 10, 0)
                && entry.route.prefix().bits() == 24
        }));
        assert!(routes
            .iter()
            .any(|entry| { entry.interface == 0 && entry.route.kind() == RouteKind::Default }));
        assert!(routes.iter().any(|entry| {
            entry.interface == 1 && entry.route.destination() == Ipv4Addr::new(127, 0, 0, 0)
        }));
    }

    #[test]
    fn orange_pi_equivalent_connected_routes_select_the_lan_listener() {
        let names = vec!["end0".to_owned()];
        let table = "Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT\n\
end0 00000000 010AA8C0 0003 0 0 100 00000000 0 0 0\n\
end0 00000000 010AA8C0 0003 0 0 1002 00000000 0 0 0\n\
end0 000AA8C0 00000000 0001 0 0 1002 00FFFFFF 0 0 0\n\
end0 000AA8C0 00000000 0001 0 0 100 00FFFFFF 0 0 0\n";
        let routes = route_records(table, &names).unwrap();
        assert_eq!(routes.len(), 3);
        assert_eq!(routes.iter().find(|r| r.route.kind() == RouteKind::DirectlyConnected)
            .unwrap().route.metric(), 100);
        let identity = InterfaceIdentity::new(2, "end0").unwrap();
        let address = Ipv4Addr::new(192, 168, 10, 198);
        let iface = InterfaceSnapshot::new(identity.clone(), InterfaceKind::Ethernet,
            OperationalState::Up, BridgeUplink::Absent,
            vec![Ipv4Assignment::new(address, Ipv4Prefix::new(24).unwrap())],
            routes.into_iter().map(|r| r.route).collect()).unwrap();
        assert_eq!(eligible_bind_addresses(&snapshot(vec![iface])), vec![(identity, address)]);
    }

    #[test]
    fn rejects_non_contiguous_masks_and_network_routes_with_host_bits() {
        assert!(mask_prefix(Ipv4Addr::new(255, 0, 255, 0)).is_none());
        let names = vec!["eth0".to_owned()];
        let table = "Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT\neth0 010AA8C0 00000000 0001 0 0 0 00FFFFFF 0 0 0\n";
        assert!(route_records(table, &names).is_err());
    }

    #[test]
    fn queued_network_change_coalesces_notifications_without_stopping_the_monitor() {
        let (sender, receiver) = mpsc::sync_channel(1);
        assert!(queue_snapshot_refresh(&sender));
        assert!(queue_snapshot_refresh(&sender));
        assert!(receiver.try_recv().is_ok());
        drop(receiver);
        assert!(!queue_snapshot_refresh(&sender));
    }

    #[test]
    fn only_what_touches_a_listener_closes_requests_or_listeners() {
        let lo = || interface(1, "lo", InterfaceKind::Loopback, "127.0.0.1", 8);
        let docker = |address| interface(7, "docker0", InterfaceKind::Virtual, address, 16);
        let reading = |interfaces: Vec<InterfaceSnapshot>| {
            let snapshot = snapshot(interfaces);
            let targets = eligible_bind_addresses(&snapshot);
            Reading { snapshot, targets }
        };
        let mut bindings = Bindings::loopback_fixture(0, 4).unwrap();
        bindings.adopt(&snapshot(vec![lo()]));
        assert_eq!(bindings.compare(&reading(vec![lo()])), Change::Same);
        // Another interface that is not served comes, then changes.
        let down = docker("172.17.0.1");
        let down = InterfaceSnapshot::new(down.identity().clone(), InterfaceKind::Virtual, OperationalState::Down,
            BridgeUplink::Absent, down.addresses().to_vec(), Vec::new()).unwrap();
        let with_docker = reading(vec![lo(), down]);
        assert_eq!(bindings.compare(&with_docker), Change::Access);
        assert!(!bindings.affects_listeners(&with_docker));
        bindings.adopt(&with_docker.snapshot);
        assert_eq!((bindings.snapshot.generation(), bindings.compare(&with_docker)), (4, Change::Same));
        // A second address to serve leaves the requests on the first one alone.
        let both = reading(vec![lo(), interface(2, "eth0", InterfaceKind::Ethernet, "192.168.50.20", 24)]);
        assert_eq!(bindings.compare(&both), Change::Listeners);
        // Here loopback is only the fallback, so its listener goes away.
        assert!(bindings.affects_listeners(&both));
        // A route that starts rejecting gives up what was admitted before it.
        let reject = Ipv4Route::reject(Ipv4Addr::new(10, 9, 0, 0), Ipv4Prefix::new(16).unwrap(), 0).unwrap();
        let blocking = InterfaceSnapshot::new(InterfaceIdentity::new(8, "wg0").unwrap(), InterfaceKind::Virtual,
            OperationalState::Down, BridgeUplink::Absent, Vec::new(), vec![reject]).unwrap();
        assert!(bindings.affects_listeners(&reading(vec![lo(), blocking])));
        // The served interface disappears.
        let gone = reading(Vec::new());
        assert_eq!(bindings.compare(&gone), Change::Listeners);
        assert!(bindings.affects_listeners(&gone));
    }

    #[test]
    fn selects_all_valid_private_interfaces_and_keeps_loopback_as_fallback_only() {
        let private = snapshot(vec![
            interface(2, "eth0", InterfaceKind::Ethernet, "192.168.50.20", 24),
            interface(3, "wlan0", InterfaceKind::Wifi, "10.20.30.4", 16),
            interface(1, "lo", InterfaceKind::Loopback, "127.0.0.1", 8),
        ]);
        assert_eq!(
            eligible_bind_addresses(&private)
                .into_iter()
                .map(|(_, address)| address)
                .collect::<Vec<_>>(),
            vec![
                "192.168.50.20".parse::<Ipv4Addr>().unwrap(),
                "10.20.30.4".parse::<Ipv4Addr>().unwrap()
            ]
        );

        let loopback_only = snapshot(vec![
            interface(1, "lo", InterfaceKind::Loopback, "127.0.0.1", 8),
            interface(4, "eth-doc", InterfaceKind::Ethernet, "203.0.113.20", 24),
        ]);
        assert_eq!(
            eligible_bind_addresses(&loopback_only)
                .into_iter()
                .map(|(_, address)| address)
                .collect::<Vec<_>>(),
            vec![Ipv4Addr::LOCALHOST]
        );
    }

    #[test]
    fn home_enp5s0_private_address_selects_its_exact_listener_ip() {
        let host_lan = snapshot(vec![interface(
            2,
            "enp5s0",
            InterfaceKind::Ethernet,
            "192.168.10.222",
            24,
        )]);
        let selected = eligible_bind_addresses(&host_lan);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].1, Ipv4Addr::new(192, 168, 10, 222));
        assert_eq!(selected[0].0.name(), "enp5s0");
        assert_eq!(host_lan.interfaces()[0].routes()[0].destination(), Ipv4Addr::new(192, 168, 10, 0));
        assert_eq!(host_lan.interfaces()[0].routes()[0].prefix().bits(), 24);
    }

    #[test]
    fn refuses_virtual_links_and_overlapping_prefixes_without_wildcard_fallback() {
        let virtual_only = snapshot(vec![interface(
            7,
            "virbr0",
            InterfaceKind::Virtual,
            "192.168.122.1",
            24,
        )]);
        assert!(eligible_bind_addresses(&virtual_only).is_empty());

        let overlap = snapshot(vec![
            interface(2, "eth0", InterfaceKind::Ethernet, "192.168.50.20", 24),
            interface(3, "wlan0", InterfaceKind::Wifi, "192.168.50.30", 24),
        ]);
        assert!(eligible_bind_addresses(&overlap).is_empty());
    }

    #[test]
    fn public_unicast_is_detected_but_never_bound_or_advertised() {
        let public_only = snapshot(vec![interface(
            8,
            "eth-public-fixture",
            InterfaceKind::Ethernet,
            "8.8.4.4",
            24,
        )]);
        assert!(public_only.has_public_ipv4_address());
        assert!(eligible_bind_addresses(&public_only).is_empty());
    }

    #[test]
    #[ignore = "sandbox denies loopback socket creation; run this case in Konsole"]
    fn explicit_loopback_fixture_binds_only_localhost() {
        use std::net::TcpStream;

        let bindings = Bindings::loopback_fixture(0, 41).unwrap();
        assert_eq!(bindings.generation, 41);
        assert_eq!(bindings.addresses, vec![Ipv4Addr::LOCALHOST]);
        assert_eq!(bindings.listeners.len(), 1);
        assert_eq!(
            bindings.listeners[0].listener.local_addr().unwrap().ip(),
            Ipv4Addr::LOCALHOST
        );
        assert_eq!(bindings.snapshot.generation(), 41);
        let address = bindings.listeners[0].listener.local_addr().unwrap();
        let std::net::SocketAddr::V4(bound) = address else {
            panic!("fixture listener must stay IPv4");
        };
        assert_eq!(bind_listener(bound).unwrap_err().kind(), io::ErrorKind::AddrInUse);
        let client = TcpStream::connect(address).unwrap();
        let (accepted, _) = bindings.listeners[0].listener.accept().unwrap();
        let std::net::SocketAddr::V4(local) = accepted.local_addr().unwrap() else {
            panic!("fixture listener must stay IPv4");
        };
        let std::net::SocketAddr::V4(peer) = accepted.peer_addr().unwrap() else {
            panic!("fixture peer must stay IPv4");
        };
        assert_eq!(
            policy::peer_network_scope(
                &bindings.snapshot,
                &bindings.listeners[0].interface,
                *local.ip(),
                *peer.ip(),
                None,
            ),
            policy::PeerScope::WithinConnectedPrefix
        );
        drop(accepted);
        drop(client);
    }
}
