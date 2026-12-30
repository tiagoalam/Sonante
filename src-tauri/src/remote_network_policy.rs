//! Pure, fail-closed network decisions used by the Linux Remote runtime.
//!
//! OS discovery and socket lifecycle live in `remote_network_runtime`; this
//! module only evaluates immutable snapshots. A local-network candidate
//! describes topology, not client authorization. Pairing and transport
//! security remain separate.

use std::{collections::HashSet, net::Ipv4Addr, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct Ipv4Prefix(u8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct InvalidPrefixLength(pub(crate) u8);

impl Ipv4Prefix {
    pub(crate) fn new(bits: u8) -> Result<Self, InvalidPrefixLength> {
        (bits <= 32)
            .then_some(Self(bits))
            .ok_or(InvalidPrefixLength(bits))
    }

    pub(crate) fn bits(self) -> u8 {
        self.0
    }

    fn mask(self) -> u32 {
        match self.0 {
            0 => 0,
            1..=32 => u32::MAX << (32 - self.0),
            _ => unreachable!("Ipv4Prefix can only be constructed for 0..=32"),
        }
    }

    pub(crate) fn network(self, address: Ipv4Addr) -> Ipv4Addr {
        Ipv4Addr::from(u32::from(address) & self.mask())
    }

    pub(crate) fn contains(self, network: Ipv4Addr, address: Ipv4Addr) -> bool {
        self.network(network) == self.network(address)
    }

    fn overlaps(self, network: Ipv4Addr, other: Self, other_network: Ipv4Addr) -> bool {
        self.contains(network, other_network) || other.contains(other_network, network)
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct InterfaceIdentity {
    index: u32,
    name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SnapshotError {
    InvalidInterfaceIndex,
    InvalidInterfaceName,
    DuplicateAddress,
    DuplicateRoute,
    ConnectedRouteHasHostBits,
    RejectRouteHasHostBits,
    InvalidDefaultRoute,
    DuplicateInterfaceIdentity,
}

impl InterfaceIdentity {
    pub(crate) fn new(index: u32, name: impl Into<String>) -> Result<Self, SnapshotError> {
        let name = name.into();
        if index == 0 {
            return Err(SnapshotError::InvalidInterfaceIndex);
        }
        if name.is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
            return Err(SnapshotError::InvalidInterfaceName);
        }
        Ok(Self { index, name })
    }

    pub(crate) fn index(&self) -> u32 {
        self.index
    }

    #[cfg(test)]
    pub(crate) fn name(&self) -> &str {
        &self.name
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InterfaceKind {
    Ethernet,
    Wifi,
    Bridge,
    Virtual,
    Loopback,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OperationalState {
    Up,
    Down,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BridgeUplink {
    VerifiedPhysical,
    Absent,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Ipv4Assignment {
    address: Ipv4Addr,
    prefix: Ipv4Prefix,
}

impl Ipv4Assignment {
    pub(crate) fn new(address: Ipv4Addr, prefix: Ipv4Prefix) -> Self {
        Self { address, prefix }
    }

    pub(crate) fn address(self) -> Ipv4Addr {
        self.address
    }

    pub(crate) fn prefix(self) -> Ipv4Prefix {
        self.prefix
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum RouteKind {
    DirectlyConnected,
    Default,
    Reject,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Ipv4Route {
    destination: Ipv4Addr,
    prefix: Ipv4Prefix,
    metric: u32,
    kind: RouteKind,
}

impl Ipv4Route {
    pub(crate) fn directly_connected(
        destination: Ipv4Addr,
        prefix: Ipv4Prefix,
        metric: u32,
    ) -> Result<Self, SnapshotError> {
        if prefix.network(destination) != destination {
            return Err(SnapshotError::ConnectedRouteHasHostBits);
        }
        Ok(Self {
            destination,
            prefix,
            metric,
            kind: RouteKind::DirectlyConnected,
        })
    }

    pub(crate) fn default(metric: u32) -> Self {
        Self {
            destination: Ipv4Addr::UNSPECIFIED,
            prefix: Ipv4Prefix(0),
            metric,
            kind: RouteKind::Default,
        }
    }

    pub(crate) fn reject(
        destination: Ipv4Addr,
        prefix: Ipv4Prefix,
        metric: u32,
    ) -> Result<Self, SnapshotError> {
        if prefix.network(destination) != destination {
            return Err(SnapshotError::RejectRouteHasHostBits);
        }
        Ok(Self {
            destination,
            prefix,
            metric,
            kind: RouteKind::Reject,
        })
    }

    pub(crate) fn destination(self) -> Ipv4Addr {
        self.destination
    }

    pub(crate) fn prefix(self) -> Ipv4Prefix {
        self.prefix
    }

    pub(crate) fn metric(self) -> u32 {
        self.metric
    }

    pub(crate) fn kind(self) -> RouteKind {
        self.kind
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct InterfaceSnapshot {
    identity: InterfaceIdentity,
    kind: InterfaceKind,
    state: OperationalState,
    bridge_uplink: BridgeUplink,
    addresses: Vec<Ipv4Assignment>,
    routes: Vec<Ipv4Route>,
}

impl InterfaceSnapshot {
    pub(crate) fn new(
        identity: InterfaceIdentity,
        kind: InterfaceKind,
        state: OperationalState,
        bridge_uplink: BridgeUplink,
        addresses: Vec<Ipv4Assignment>,
        routes: Vec<Ipv4Route>,
    ) -> Result<Self, SnapshotError> {
        let mut seen_addresses = HashSet::new();
        if addresses
            .iter()
            .any(|address| !seen_addresses.insert(address.address))
        {
            return Err(SnapshotError::DuplicateAddress);
        }
        let mut seen_routes = HashSet::new();
        if routes.iter().any(|route| !seen_routes.insert(*route)) {
            return Err(SnapshotError::DuplicateRoute);
        }
        if routes.iter().any(|route| {
            route.kind == RouteKind::Default
                && (route.destination != Ipv4Addr::UNSPECIFIED || route.prefix.bits() != 0)
        }) {
            return Err(SnapshotError::InvalidDefaultRoute);
        }
        Ok(Self {
            identity,
            kind,
            state,
            bridge_uplink,
            addresses,
            routes,
        })
    }

    pub(crate) fn identity(&self) -> &InterfaceIdentity {
        &self.identity
    }

    #[cfg(test)]
    pub(crate) fn kind(&self) -> InterfaceKind {
        self.kind
    }

    pub(crate) fn state(&self) -> OperationalState {
        self.state
    }

    pub(crate) fn addresses(&self) -> &[Ipv4Assignment] {
        &self.addresses
    }

    pub(crate) fn routes(&self) -> &[Ipv4Route] {
        &self.routes
    }
}

/// One immutable, internally consistent view supplied by the Linux collector.
/// Fields are private and no mutation API is exposed to policy consumers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NetworkSnapshot {
    generation: u64,
    interfaces: Arc<[InterfaceSnapshot]>,
}

impl NetworkSnapshot {
    pub(crate) fn new(
        generation: u64,
        interfaces: Vec<InterfaceSnapshot>,
    ) -> Result<Self, SnapshotError> {
        let mut seen_indices = HashSet::new();
        let mut seen_names = HashSet::new();
        for interface in &interfaces {
            if !seen_indices.insert(interface.identity.index)
                || !seen_names.insert(interface.identity.name.as_str())
            {
                return Err(SnapshotError::DuplicateInterfaceIdentity);
            }
        }
        Ok(Self {
            generation,
            interfaces: interfaces.into(),
        })
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// The same view, kept under the generation of the listeners that use it.
    pub(crate) fn at_generation(&self, generation: u64) -> Self {
        Self { generation, interfaces: self.interfaces.clone() }
    }

    pub(crate) fn interfaces(&self) -> &[InterfaceSnapshot] {
        &self.interfaces
    }

    pub(crate) fn has_public_ipv4_address(&self) -> bool {
        self.interfaces.iter().any(|interface| {
            interface.addresses.iter().any(|assignment| {
                classify_ipv4(assignment.address) == Ipv4AddressClass::PublicUnicast
            })
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Ipv4AddressClass {
    Loopback,
    Private,
    LinkLocal,
    PublicUnicast,
    SharedAddressSpace,
    Documentation,
    Benchmarking,
    ProtocolSpecial,
    Unspecified,
    Multicast,
    LimitedBroadcast,
    Reserved,
}

pub(crate) fn classify_ipv4(address: Ipv4Addr) -> Ipv4AddressClass {
    let value = u32::from(address);
    if address.is_loopback() {
        Ipv4AddressClass::Loopback
    } else if address.is_unspecified() || in_prefix(value, 0x0000_0000, 8) {
        Ipv4AddressClass::Unspecified
    } else if address.is_private() {
        Ipv4AddressClass::Private
    } else if address.is_link_local() {
        Ipv4AddressClass::LinkLocal
    } else if in_prefix(value, 0x6440_0000, 10) {
        Ipv4AddressClass::SharedAddressSpace
    // Conservatively exclude special-purpose blocks, including globally
    // reachable anycast/service allocations in IANA's registry.
    } else if in_prefix(value, 0xc000_0000, 24)
        || in_prefix(value, 0xc01f_c400, 24)
        || in_prefix(value, 0xc034_c100, 24)
        || in_prefix(value, 0xc058_6300, 24)
        || in_prefix(value, 0xc0af_3000, 24)
    {
        Ipv4AddressClass::ProtocolSpecial
    } else if in_prefix(value, 0xc000_0200, 24)
        || in_prefix(value, 0xc633_6400, 24)
        || in_prefix(value, 0xcb00_7100, 24)
    {
        Ipv4AddressClass::Documentation
    } else if in_prefix(value, 0xc612_0000, 15) {
        Ipv4AddressClass::Benchmarking
    } else if address.is_multicast() {
        Ipv4AddressClass::Multicast
    } else if address == Ipv4Addr::BROADCAST {
        Ipv4AddressClass::LimitedBroadcast
    } else if in_prefix(value, 0xf000_0000, 4) {
        Ipv4AddressClass::Reserved
    } else {
        Ipv4AddressClass::PublicUnicast
    }
}

fn in_prefix(address: u32, network: u32, bits: u8) -> bool {
    let mask = if bits == 0 {
        0
    } else {
        u32::MAX << (32 - bits)
    };
    (address & mask) == network
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AccessPolicy;

impl AccessPolicy {
    pub(crate) fn automatic_local_only() -> Self {
        Self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EligibilityReason {
    LocalNetworkCandidate,
    /// Loopback is a local-only fallback when no supported LAN is available.
    LoopbackFallback,
    PublicAddressExcluded,
    InterfaceDown,
    InterfaceStateUnknown,
    LoopbackInterface,
    VirtualInterfaceNeedsExplicitEnablement,
    BridgeUplinkUnverified,
    UnsupportedInterfaceKind,
    NoIpv4Address,
    LoopbackAddress,
    UnspecifiedAddress,
    SharedAddressSpace,
    DocumentationAddress,
    ProtocolSpecialAddress,
    BenchmarkingAddress,
    MulticastAddress,
    BroadcastAddress,
    ReservedAddress,
    PrefixTooBroad,
    InterfaceUsesNetworkAddress,
    InterfaceUsesBroadcastAddress,
    MissingConnectedRoute,
    AmbiguousConnectedRoute,
    RejectedPrefix,
    OverlappingConnectedPrefix,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AddressDecision {
    interface: InterfaceIdentity,
    address: Option<Ipv4Addr>,
    prefix: Option<Ipv4Prefix>,
    address_class: Option<Ipv4AddressClass>,
    reason: EligibilityReason,
}

impl AddressDecision {
    pub(crate) fn interface(&self) -> &InterfaceIdentity {
        &self.interface
    }

    pub(crate) fn address(&self) -> Option<Ipv4Addr> {
        self.address
    }

    #[allow(dead_code)]
    pub(crate) fn prefix(&self) -> Option<Ipv4Prefix> {
        self.prefix
    }

    pub(crate) fn address_class(&self) -> Option<Ipv4AddressClass> {
        self.address_class
    }

    pub(crate) fn reason(&self) -> EligibilityReason {
        self.reason
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PolicyEvaluation {
    decisions: Vec<AddressDecision>,
}

impl PolicyEvaluation {
    pub(crate) fn decisions(&self) -> &[AddressDecision] {
        &self.decisions
    }
}

pub(crate) fn evaluate(snapshot: &NetworkSnapshot, _policy: &AccessPolicy) -> PolicyEvaluation {
    let mut decisions = Vec::new();
    for interface in snapshot.interfaces() {
        if interface.addresses.is_empty() {
            decisions.push(AddressDecision {
                interface: interface.identity.clone(),
                address: None,
                prefix: None,
                address_class: None,
                reason: EligibilityReason::NoIpv4Address,
            });
            continue;
        }
        for assignment in &interface.addresses {
            let address_class = classify_ipv4(assignment.address);
            let reason = evaluate_assignment(snapshot, interface, *assignment, address_class);
            decisions.push(AddressDecision {
                interface: interface.identity.clone(),
                address: Some(assignment.address),
                prefix: Some(assignment.prefix),
                address_class: Some(address_class),
                reason,
            });
        }
    }
    PolicyEvaluation { decisions }
}

fn evaluate_assignment(
    snapshot: &NetworkSnapshot,
    interface: &InterfaceSnapshot,
    assignment: Ipv4Assignment,
    address_class: Ipv4AddressClass,
) -> EligibilityReason {
    match interface.state {
        OperationalState::Up => {}
        OperationalState::Down => return EligibilityReason::InterfaceDown,
        OperationalState::Unknown => return EligibilityReason::InterfaceStateUnknown,
    }

    if address_class == Ipv4AddressClass::Loopback {
        if interface.kind != InterfaceKind::Loopback {
            return EligibilityReason::LoopbackInterface;
        }
        // The active fallback is intentionally limited to 127/8. It can never
        // turn an arbitrary interface address into a local-only endpoint.
        if assignment.prefix.bits() < 8
            || assignment.prefix.network(assignment.address) != Ipv4Addr::new(127, 0, 0, 0)
        {
            return EligibilityReason::PrefixTooBroad;
        }
        if host_address_reason(assignment.address, assignment.prefix).is_some() {
            return EligibilityReason::InterfaceUsesNetworkAddress;
        }
        let route = match directly_connected_route(interface, assignment) {
            Ok(route) => route,
            Err(reason) => return reason,
        };
        if has_overlapping_reject_route(snapshot, route)
            || has_overlapping_connected_prefix(snapshot, interface, route)
        {
            return EligibilityReason::OverlappingConnectedPrefix;
        }
        return EligibilityReason::LoopbackFallback;
    }

    match interface.kind {
        InterfaceKind::Ethernet | InterfaceKind::Wifi => {}
        InterfaceKind::Bridge if interface.bridge_uplink == BridgeUplink::VerifiedPhysical => {}
        InterfaceKind::Bridge => return EligibilityReason::BridgeUplinkUnverified,
        InterfaceKind::Virtual => {
            return EligibilityReason::VirtualInterfaceNeedsExplicitEnablement
        }
        InterfaceKind::Loopback => return EligibilityReason::LoopbackInterface,
        InterfaceKind::Other => return EligibilityReason::UnsupportedInterfaceKind,
    }

    match address_class {
        Ipv4AddressClass::Private | Ipv4AddressClass::LinkLocal => {}
        Ipv4AddressClass::PublicUnicast => return EligibilityReason::PublicAddressExcluded,
        Ipv4AddressClass::Loopback => return EligibilityReason::LoopbackAddress,
        Ipv4AddressClass::Unspecified => return EligibilityReason::UnspecifiedAddress,
        Ipv4AddressClass::SharedAddressSpace => return EligibilityReason::SharedAddressSpace,
        Ipv4AddressClass::Documentation => return EligibilityReason::DocumentationAddress,
        Ipv4AddressClass::ProtocolSpecial => return EligibilityReason::ProtocolSpecialAddress,
        Ipv4AddressClass::Benchmarking => return EligibilityReason::BenchmarkingAddress,
        Ipv4AddressClass::Multicast => return EligibilityReason::MulticastAddress,
        Ipv4AddressClass::LimitedBroadcast => return EligibilityReason::BroadcastAddress,
        Ipv4AddressClass::Reserved => return EligibilityReason::ReservedAddress,
    }

    if assignment.prefix.bits() == 0 {
        return EligibilityReason::PrefixTooBroad;
    }
    if let Some(reason) = host_address_reason(assignment.address, assignment.prefix) {
        return reason;
    }
    let route = match directly_connected_route(interface, assignment) {
        Ok(route) => route,
        Err(reason) => return reason,
    };
    if has_overlapping_reject_route(snapshot, route) {
        return EligibilityReason::RejectedPrefix;
    }
    if has_overlapping_connected_prefix(snapshot, interface, route) {
        return EligibilityReason::OverlappingConnectedPrefix;
    }
    EligibilityReason::LocalNetworkCandidate
}

fn host_address_reason(address: Ipv4Addr, prefix: Ipv4Prefix) -> Option<EligibilityReason> {
    if prefix.bits() > 30 {
        return None;
    }
    let network = u32::from(prefix.network(address));
    let broadcast = network | !prefix.mask();
    if u32::from(address) == network {
        Some(EligibilityReason::InterfaceUsesNetworkAddress)
    } else if u32::from(address) == broadcast {
        Some(EligibilityReason::InterfaceUsesBroadcastAddress)
    } else {
        None
    }
}

fn directly_connected_route(
    interface: &InterfaceSnapshot,
    assignment: Ipv4Assignment,
) -> Result<Ipv4Route, EligibilityReason> {
    let network = assignment.prefix.network(assignment.address);
    let mut matching = interface.routes.iter().copied().filter(|route| {
        route.kind == RouteKind::DirectlyConnected
            && route.destination == network
            && route.prefix == assignment.prefix
    });
    let Some(route) = matching.next() else {
        return Err(EligibilityReason::MissingConnectedRoute);
    };
    if matching.next().is_some() {
        return Err(EligibilityReason::AmbiguousConnectedRoute);
    }
    Ok(route)
}

fn has_overlapping_connected_prefix(
    snapshot: &NetworkSnapshot,
    interface: &InterfaceSnapshot,
    route: Ipv4Route,
) -> bool {
    snapshot.interfaces().iter().any(|other| {
        other.identity != interface.identity
            && other.state == OperationalState::Up
            && other.routes.iter().any(|other_route| {
                other_route.kind == RouteKind::DirectlyConnected
                    && route.prefix.overlaps(
                        route.destination,
                        other_route.prefix,
                        other_route.destination,
                    )
            })
    })
}

fn has_overlapping_reject_route(snapshot: &NetworkSnapshot, connected: Ipv4Route) -> bool {
    snapshot.interfaces().iter().any(|interface| {
        interface.state == OperationalState::Up
            && interface.routes.iter().any(|route| {
                route.kind == RouteKind::Reject
                    && route.prefix.overlaps(
                        route.destination,
                        connected.prefix,
                        connected.destination,
                    )
            })
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PeerScope {
    WithinConnectedPrefix,
    OutsideConnectedPrefix,
    InterfaceNotFound,
    LocalAddressNotAssigned,
    InterfaceNotOperational,
    MissingConnectedRoute,
    AmbiguousConnectedRoute,
    RejectedPrefix,
    AmbiguousConnectedPrefix,
    IngressInterfaceUnknown,
    IngressInterfaceMismatch,
    PeerIsNetworkOrBroadcastAddress,
}

/// Compares topology only. WithinConnectedPrefix is not authorization; callers
/// must still enforce pairing, tokens, and request policy.
pub(crate) fn peer_network_scope(
    snapshot: &NetworkSnapshot,
    local_interface: &InterfaceIdentity,
    local_address: Ipv4Addr,
    peer_address: Ipv4Addr,
    ingress_interface: Option<&InterfaceIdentity>,
) -> PeerScope {
    let Some(interface) = snapshot
        .interfaces()
        .iter()
        .find(|interface| &interface.identity == local_interface)
    else {
        return PeerScope::InterfaceNotFound;
    };
    if interface.state != OperationalState::Up {
        return PeerScope::InterfaceNotOperational;
    }
    let Some(assignment) = interface
        .addresses
        .iter()
        .copied()
        .find(|assignment| assignment.address == local_address)
    else {
        return PeerScope::LocalAddressNotAssigned;
    };
    let route = match directly_connected_route(interface, assignment) {
        Ok(route) => route,
        Err(EligibilityReason::AmbiguousConnectedRoute) => {
            return PeerScope::AmbiguousConnectedRoute
        }
        Err(_) => return PeerScope::MissingConnectedRoute,
    };
    if has_overlapping_reject_route(snapshot, route) {
        return PeerScope::RejectedPrefix;
    }
    if ingress_interface.is_some_and(|ingress| ingress != local_interface) {
        return PeerScope::IngressInterfaceMismatch;
    }
    if classify_ipv4(local_address) == Ipv4AddressClass::LinkLocal {
        match ingress_interface {
            Some(ingress) if ingress == local_interface => {}
            Some(_) => return PeerScope::IngressInterfaceMismatch,
            None => return PeerScope::IngressInterfaceUnknown,
        }
    }
    if ingress_interface.is_none() && has_overlapping_connected_prefix(snapshot, interface, route) {
        return PeerScope::AmbiguousConnectedPrefix;
    }
    if host_address_reason(peer_address, assignment.prefix).is_some() {
        return PeerScope::PeerIsNetworkOrBroadcastAddress;
    }
    if assignment.prefix.contains(local_address, peer_address) {
        PeerScope::WithinConnectedPrefix
    } else {
        PeerScope::OutsideConnectedPrefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix(bits: u8) -> Ipv4Prefix {
        Ipv4Prefix::new(bits).unwrap()
    }

    fn identity(index: u32, name: &str) -> InterfaceIdentity {
        InterfaceIdentity::new(index, name).unwrap()
    }

    fn iface(
        index: u32,
        name: &str,
        kind: InterfaceKind,
        state: OperationalState,
        ip: &str,
        bits: u8,
    ) -> InterfaceSnapshot {
        let address = ip.parse::<Ipv4Addr>().unwrap();
        let prefix = prefix(bits);
        let assignment = Ipv4Assignment::new(address, prefix);
        let route = Ipv4Route::directly_connected(prefix.network(address), prefix, 100).unwrap();
        InterfaceSnapshot::new(
            identity(index, name),
            kind,
            state,
            if kind == InterfaceKind::Bridge {
                BridgeUplink::VerifiedPhysical
            } else {
                BridgeUplink::Unknown
            },
            vec![assignment],
            vec![route],
        )
        .unwrap()
    }

    fn snapshot(interfaces: Vec<InterfaceSnapshot>) -> NetworkSnapshot {
        NetworkSnapshot::new(7, interfaces).unwrap()
    }

    fn local_policy() -> AccessPolicy {
        AccessPolicy::automatic_local_only()
    }

    fn reason(evaluation: &PolicyEvaluation, interface_index: u32) -> EligibilityReason {
        evaluation
            .decisions()
            .iter()
            .find(|decision| decision.interface().index() == interface_index)
            .unwrap()
            .reason()
    }

    #[test]
    fn classifies_ipv4_scope_and_current_special_purpose_ranges() {
        for address in ["10.2.3.4", "172.31.4.5", "192.168.50.10"] {
            assert_eq!(
                classify_ipv4(address.parse().unwrap()),
                Ipv4AddressClass::Private
            );
        }
        assert_eq!(
            classify_ipv4("169.254.12.4".parse().unwrap()),
            Ipv4AddressClass::LinkLocal
        );
        assert_eq!(
            classify_ipv4("127.1.2.3".parse().unwrap()),
            Ipv4AddressClass::Loopback
        );
        // Classifier-only address; the test opens no sockets and sends no traffic.
        assert_eq!(
            classify_ipv4("8.8.8.8".parse().unwrap()),
            Ipv4AddressClass::PublicUnicast
        );
        assert_eq!(
            classify_ipv4("100.64.0.1".parse().unwrap()),
            Ipv4AddressClass::SharedAddressSpace
        );
        assert_eq!(
            classify_ipv4("198.18.0.1".parse().unwrap()),
            Ipv4AddressClass::Benchmarking
        );
        assert_eq!(
            classify_ipv4("192.0.0.1".parse().unwrap()),
            Ipv4AddressClass::ProtocolSpecial
        );
        for address in [
            "192.31.196.1",
            "192.52.193.5",
            "192.88.99.2",
            "192.175.48.2",
        ] {
            assert_eq!(
                classify_ipv4(address.parse().unwrap()),
                Ipv4AddressClass::ProtocolSpecial
            );
        }
        assert_eq!(
            classify_ipv4("224.0.0.1".parse().unwrap()),
            Ipv4AddressClass::Multicast
        );
        assert_eq!(
            classify_ipv4("240.0.0.1".parse().unwrap()),
            Ipv4AddressClass::Reserved
        );
        assert_eq!(
            classify_ipv4(Ipv4Addr::BROADCAST),
            Ipv4AddressClass::LimitedBroadcast
        );
        assert_eq!(
            classify_ipv4(Ipv4Addr::UNSPECIFIED),
            Ipv4AddressClass::Unspecified
        );
    }

    #[test]
    fn documentation_addresses_are_not_public_unicast_or_candidates() {
        for address in ["192.0.2.10", "198.51.100.20", "203.0.113.30"] {
            assert_eq!(
                classify_ipv4(address.parse().unwrap()),
                Ipv4AddressClass::Documentation
            );
        }
        let fixture = iface(
            1,
            "eth-test",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "203.0.113.30",
            27,
        );
        let result = evaluate(&snapshot(vec![fixture]), &local_policy());
        assert_eq!(reason(&result, 1), EligibilityReason::DocumentationAddress);

    }

    #[test]
    fn home_ethernet_and_wifi_interfaces_are_candidates_without_authorizing_peers() {
        let ethernet = iface(
            2,
            "enp1s0",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "192.168.50.10",
            24,
        );
        let wifi = iface(
            3,
            "wlan0",
            InterfaceKind::Wifi,
            OperationalState::Up,
            "10.20.30.4",
            16,
        );
        let network = snapshot(vec![ethernet, wifi]);
        let result = evaluate(&network, &local_policy());
        assert_eq!(result.decisions().len(), 2);
        assert!(result
            .decisions()
            .iter()
            .all(|decision| decision.reason() == EligibilityReason::LocalNetworkCandidate));
        assert_eq!(network.generation(), 7);
        assert_eq!(network.interfaces()[0].routes()[0].metric(), 100);
        assert_eq!(network.interfaces()[0].kind(), InterfaceKind::Ethernet);
        assert_eq!(network.interfaces()[0].state(), OperationalState::Up);
        assert_eq!(network.interfaces()[0].addresses()[0].prefix().bits(), 24);
    }

    #[test]
    fn interface_state_and_type_fail_closed_for_down_loopback_virtual_and_unknown_links() {
        let down = iface(
            1,
            "eth-down",
            InterfaceKind::Ethernet,
            OperationalState::Down,
            "192.168.1.4",
            24,
        );
        let loopback = iface(
            2,
            "lo",
            InterfaceKind::Loopback,
            OperationalState::Up,
            "192.168.2.4",
            24,
        );
        let virtual_link = iface(
            3,
            "wg0",
            InterfaceKind::Virtual,
            OperationalState::Up,
            "10.8.0.2",
            24,
        );
        let unknown = iface(
            4,
            "other0",
            InterfaceKind::Other,
            OperationalState::Up,
            "192.168.4.5",
            24,
        );
        let state_unknown = iface(
            5,
            "eth-unknown",
            InterfaceKind::Ethernet,
            OperationalState::Unknown,
            "192.168.5.5",
            24,
        );
        let result = evaluate(
            &snapshot(vec![down, loopback, virtual_link, unknown, state_unknown]),
            &local_policy(),
        );
        assert_eq!(reason(&result, 1), EligibilityReason::InterfaceDown);
        assert_eq!(reason(&result, 2), EligibilityReason::LoopbackInterface);
        assert_eq!(
            reason(&result, 3),
            EligibilityReason::VirtualInterfaceNeedsExplicitEnablement
        );
        assert_eq!(
            reason(&result, 4),
            EligibilityReason::UnsupportedInterfaceKind
        );
        assert_eq!(reason(&result, 5), EligibilityReason::InterfaceStateUnknown);
    }

    #[test]
    fn loopback_is_an_automatic_local_fallback_with_a_verified_127_prefix() {
        let loopback = iface(
            1,
            "lo",
            InterfaceKind::Loopback,
            OperationalState::Up,
            "127.0.0.1",
            8,
        );
        assert_eq!(
            reason(&evaluate(&snapshot(vec![loopback]), &local_policy()), 1),
            EligibilityReason::LoopbackFallback
        );

        let invalid = iface(
            2,
            "lo",
            InterfaceKind::Loopback,
            OperationalState::Up,
            "127.0.0.1",
            7,
        );
        assert_eq!(
            reason(&evaluate(&snapshot(vec![invalid]), &local_policy()), 2),
            EligibilityReason::PrefixTooBroad
        );

        let misassigned_loopback = iface(
            3,
            "eth0",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "127.0.0.1",
            8,
        );
        assert_eq!(
            reason(
                &evaluate(&snapshot(vec![misassigned_loopback]), &local_policy()),
                3
            ),
            EligibilityReason::LoopbackInterface
        );
    }

    #[test]
    fn bridge_needs_verified_physical_uplink() {
        let mut connected = iface(
            1,
            "br-lan",
            InterfaceKind::Bridge,
            OperationalState::Up,
            "192.168.10.2",
            24,
        );
        let mut isolated = iface(
            2,
            "br-test",
            InterfaceKind::Bridge,
            OperationalState::Up,
            "192.168.20.2",
            24,
        );
        let mut unknown = iface(
            3,
            "br-unknown",
            InterfaceKind::Bridge,
            OperationalState::Up,
            "192.168.30.2",
            24,
        );
        connected.bridge_uplink = BridgeUplink::VerifiedPhysical;
        isolated.bridge_uplink = BridgeUplink::Absent;
        unknown.bridge_uplink = BridgeUplink::Unknown;
        let result = evaluate(
            &snapshot(vec![connected, isolated, unknown]),
            &local_policy(),
        );
        assert_eq!(reason(&result, 1), EligibilityReason::LocalNetworkCandidate);
        assert_eq!(
            reason(&result, 2),
            EligibilityReason::BridgeUplinkUnverified
        );
        assert_eq!(
            reason(&result, 3),
            EligibilityReason::BridgeUplinkUnverified
        );
    }

    #[test]
    fn virtual_links_are_not_automatically_eligible() {
        let virtual_link = iface(
            9,
            "wg0",
            InterfaceKind::Virtual,
            OperationalState::Up,
            "10.8.0.2",
            24,
        );
        let network = snapshot(vec![virtual_link]);
        assert_eq!(
            reason(&evaluate(&network, &local_policy()), 9),
            EligibilityReason::VirtualInterfaceNeedsExplicitEnablement
        );
    }

    #[test]
    fn default_route_does_not_substitute_for_direct_prefix_evidence() {
        let address = Ipv4Assignment::new("192.168.1.4".parse().unwrap(), prefix(24));
        let default_only = InterfaceSnapshot::new(
            identity(1, "eth0"),
            InterfaceKind::Ethernet,
            OperationalState::Up,
            BridgeUplink::Unknown,
            vec![address],
            vec![Ipv4Route::default(10)],
        )
        .unwrap();
        let result = evaluate(&snapshot(vec![default_only]), &local_policy());
        assert_eq!(reason(&result, 1), EligibilityReason::MissingConnectedRoute);

        let address = Ipv4Assignment::new("192.168.2.4".parse().unwrap(), prefix(24));
        let route =
            Ipv4Route::directly_connected("192.168.2.0".parse().unwrap(), prefix(24), 10).unwrap();
        let ambiguous = InterfaceSnapshot::new(
            identity(2, "eth1"),
            InterfaceKind::Ethernet,
            OperationalState::Up,
            BridgeUplink::Unknown,
            vec![address],
            vec![
                route,
                Ipv4Route {
                    metric: 20,
                    ..route
                },
            ],
        )
        .unwrap();
        assert_eq!(
            reason(&evaluate(&snapshot(vec![ambiguous]), &local_policy()), 2),
            EligibilityReason::AmbiguousConnectedRoute
        );

        let address = Ipv4Assignment::new("192.168.3.4".parse().unwrap(), prefix(24));
        let connected =
            Ipv4Route::directly_connected("192.168.3.0".parse().unwrap(), prefix(24), 10).unwrap();
        let reject = Ipv4Route::reject("192.168.3.128".parse().unwrap(), prefix(25), 5).unwrap();
        let rejected = InterfaceSnapshot::new(
            identity(3, "eth2"),
            InterfaceKind::Ethernet,
            OperationalState::Up,
            BridgeUplink::Unknown,
            vec![address],
            vec![connected, reject],
        )
        .unwrap();
        assert_eq!(
            reason(&evaluate(&snapshot(vec![rejected]), &local_policy()), 3),
            EligibilityReason::RejectedPrefix
        );
    }

    #[test]
    fn network_broadcast_and_too_broad_prefix_assignments_are_rejected() {
        let network_address = iface(
            1,
            "net",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "192.168.1.0",
            24,
        );
        let broadcast = iface(
            2,
            "broadcast",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "192.168.2.255",
            24,
        );
        let zero_prefix = iface(
            3,
            "broad",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "10.1.2.3",
            0,
        );
        let result = evaluate(
            &snapshot(vec![network_address, broadcast, zero_prefix]),
            &local_policy(),
        );
        assert_eq!(
            reason(&result, 1),
            EligibilityReason::InterfaceUsesNetworkAddress
        );
        assert_eq!(
            reason(&result, 2),
            EligibilityReason::InterfaceUsesBroadcastAddress
        );
        assert_eq!(reason(&result, 3), EligibilityReason::PrefixTooBroad);
        assert!(Ipv4Prefix::new(32).is_ok());
        assert_eq!(Ipv4Prefix::new(33), Err(InvalidPrefixLength(33)));
    }

    #[test]
    fn valid_host_prefix_boundaries_and_peer_network_broadcast_are_explicit() {
        for (index, address, bits) in [(1, "192.168.1.10", 31), (2, "192.168.2.10", 32)] {
            let interface = iface(
                index,
                "point-to-point",
                InterfaceKind::Ethernet,
                OperationalState::Up,
                address,
                bits,
            );
            assert_eq!(
                reason(
                    &evaluate(&snapshot(vec![interface]), &local_policy()),
                    index
                ),
                EligibilityReason::LocalNetworkCandidate
            );
        }
        let interface = iface(
            3,
            "eth0",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "192.168.4.4",
            24,
        );
        let id = interface.identity().clone();
        let network = snapshot(vec![interface]);
        assert_eq!(
            peer_network_scope(
                &network,
                &id,
                "192.168.4.4".parse().unwrap(),
                "192.168.4.0".parse().unwrap(),
                None,
            ),
            PeerScope::PeerIsNetworkOrBroadcastAddress
        );
        assert_eq!(
            peer_network_scope(
                &network,
                &id,
                "192.168.4.4".parse().unwrap(),
                "192.168.4.255".parse().unwrap(),
                None,
            ),
            PeerScope::PeerIsNetworkOrBroadcastAddress
        );
    }

    #[test]
    fn overlapping_connected_prefixes_are_rejected_but_distinct_networks_are_supported() {
        let first = iface(
            1,
            "eth0",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "192.168.1.10",
            24,
        );
        let overlap = iface(
            2,
            "wlan0",
            InterfaceKind::Wifi,
            OperationalState::Up,
            "192.168.1.130",
            25,
        );
        let distinct = iface(
            3,
            "eth1",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "10.2.0.2",
            24,
        );
        let result = evaluate(&snapshot(vec![first, overlap, distinct]), &local_policy());
        assert_eq!(
            reason(&result, 1),
            EligibilityReason::OverlappingConnectedPrefix
        );
        assert_eq!(
            reason(&result, 2),
            EligibilityReason::OverlappingConnectedPrefix
        );
        assert_eq!(reason(&result, 3), EligibilityReason::LocalNetworkCandidate);
    }

    #[test]
    fn public_addresses_are_detected_but_never_selected_as_listener_candidates() {
        let address = iface(
            1,
            "eth-public",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "8.8.4.4",
            24,
        );
        let public_network = snapshot(vec![address]);
        assert!(public_network.has_public_ipv4_address());
        assert_eq!(
            reason(&evaluate(&public_network, &local_policy()), 1),
            EligibilityReason::PublicAddressExcluded
        );

        let private = snapshot(vec![iface(
            2,
            "eth-home",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "192.168.1.10",
            24,
        )]);
        assert!(!private.has_public_ipv4_address());
    }

    #[test]
    fn special_addresses_are_rejected_by_the_automatic_policy() {
        for (index, address, expected) in [
            (1, "100.64.1.2", EligibilityReason::SharedAddressSpace),
            (2, "192.0.2.10", EligibilityReason::DocumentationAddress),
            (3, "198.18.0.4", EligibilityReason::BenchmarkingAddress),
            (4, "224.0.0.1", EligibilityReason::MulticastAddress),
            (5, "240.0.0.1", EligibilityReason::ReservedAddress),
            (6, "255.255.255.255", EligibilityReason::BroadcastAddress),
        ] {
            let interface = iface(
                index,
                "special",
                InterfaceKind::Ethernet,
                OperationalState::Up,
                address,
                24,
            );
            assert_eq!(
                reason(&evaluate(&snapshot(vec![interface]), &local_policy()), index),
                expected
            );
        }
    }

    #[test]
    fn snapshot_rejects_duplicate_interface_identity() {
        assert_eq!(
            NetworkSnapshot::new(
                8,
                vec![
                    iface(
                        5,
                        "dup",
                        InterfaceKind::Ethernet,
                        OperationalState::Up,
                        "10.1.0.5",
                        24
                    ),
                    iface(
                        5,
                        "dup2",
                        InterfaceKind::Ethernet,
                        OperationalState::Up,
                        "10.2.0.5",
                        24
                    ),
                ],
            ),
            Err(SnapshotError::DuplicateInterfaceIdentity)
        );
    }

    #[test]
    fn peer_scope_relates_local_address_prefix_and_client_without_authorizing_it() {
        let lan = iface(
            1,
            "eth0",
            InterfaceKind::Ethernet,
            OperationalState::Up,
            "192.168.50.10",
            24,
        );
        let link_local = iface(
            2,
            "wlan0",
            InterfaceKind::Wifi,
            OperationalState::Up,
            "169.254.12.4",
            16,
        );
        let network = snapshot(vec![lan, link_local]);
        let lan_id = identity(1, "eth0");
        assert_eq!(
            peer_network_scope(
                &network,
                &lan_id,
                "192.168.50.10".parse().unwrap(),
                "192.168.50.200".parse().unwrap(),
                None,
            ),
            PeerScope::WithinConnectedPrefix
        );
        assert_eq!(
            peer_network_scope(
                &network,
                &lan_id,
                "192.168.50.10".parse().unwrap(),
                "192.168.51.2".parse().unwrap(),
                None,
            ),
            PeerScope::OutsideConnectedPrefix
        );
        assert_eq!(
            peer_network_scope(
                &network,
                &lan_id,
                "192.168.50.11".parse().unwrap(),
                "192.168.50.2".parse().unwrap(),
                None,
            ),
            PeerScope::LocalAddressNotAssigned
        );
        let wifi_id = identity(2, "wlan0");
        assert_eq!(
            peer_network_scope(
                &network,
                &wifi_id,
                "169.254.12.4".parse().unwrap(),
                "169.254.12.20".parse().unwrap(),
                None,
            ),
            PeerScope::IngressInterfaceUnknown
        );
        assert_eq!(
            peer_network_scope(
                &network,
                &wifi_id,
                "169.254.12.4".parse().unwrap(),
                "169.254.12.20".parse().unwrap(),
                Some(&wifi_id),
            ),
            PeerScope::WithinConnectedPrefix
        );
        assert_eq!(
            peer_network_scope(
                &network,
                &wifi_id,
                "169.254.12.4".parse().unwrap(),
                "169.254.12.20".parse().unwrap(),
                Some(&lan_id),
            ),
            PeerScope::IngressInterfaceMismatch
        );
    }

    #[test]
    fn constructors_reject_invalid_prefixes_duplicate_metadata_and_host_bits() {
        assert_eq!(Ipv4Prefix::new(33), Err(InvalidPrefixLength(33)));
        assert_eq!(
            InterfaceIdentity::new(0, "eth0"),
            Err(SnapshotError::InvalidInterfaceIndex)
        );
        assert_eq!(
            Ipv4Route::directly_connected("192.168.1.1".parse().unwrap(), prefix(24), 10),
            Err(SnapshotError::ConnectedRouteHasHostBits)
        );
        assert_eq!(
            Ipv4Route::reject("192.168.1.1".parse().unwrap(), prefix(24), 10),
            Err(SnapshotError::RejectRouteHasHostBits)
        );
        let route =
            Ipv4Route::directly_connected("192.168.1.0".parse().unwrap(), prefix(24), 10).unwrap();
        assert_eq!(
            route.destination(),
            "192.168.1.0".parse::<Ipv4Addr>().unwrap()
        );
        assert_eq!(route.kind(), RouteKind::DirectlyConnected);
        let assignment = Ipv4Assignment::new("192.168.1.2".parse().unwrap(), prefix(24));
        assert_eq!(
            assignment.address(),
            "192.168.1.2".parse::<Ipv4Addr>().unwrap()
        );
        assert_eq!(
            InterfaceSnapshot::new(
                identity(1, "eth0"),
                InterfaceKind::Ethernet,
                OperationalState::Up,
                BridgeUplink::Unknown,
                vec![
                    assignment,
                    Ipv4Assignment::new(assignment.address(), prefix(25)),
                ],
                vec![route],
            ),
            Err(SnapshotError::DuplicateAddress)
        );
        assert_eq!(identity(7, "eth7").name(), "eth7");
    }
}
