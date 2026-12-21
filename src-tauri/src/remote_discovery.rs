//! Best-effort DNS-SD advertisement for the explicitly enabled LAN remote.
use crate::remote::DISCOVERY_PROTOCOL_VERSION;
use mdns_sd::{DaemonEvent, IfKind, ServiceDaemon, ServiceInfo};
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

const SERVICE_TYPE: &str = "_sonante._tcp.local.";

fn descriptor(port: u16, instance_id: &str, addresses: &[Ipv4Addr], equipment: &crate::remote::Equipment) -> Result<ServiceInfo, ()> {
    if port < 1024
        || instance_id.len() != 32
        || !instance_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        || addresses.is_empty()
        || addresses.iter().any(|address| !address.is_private())
    {
        return Err(());
    }
    let advertised_name = equipment.display_name_for(instance_id);
    let name = format!("Sonante Remote {}", &instance_id[..6]);
    let hostname = format!("sonante-{instance_id}.local.");
    let properties = [
        ("protocol", DISCOVERY_PROTOCOL_VERSION),
        ("instance_id", instance_id),
        ("name", advertised_name.as_str()),
        ("mode", equipment.mode_key()),
    ];
    let ips = addresses
        .iter()
        .copied()
        .map(IpAddr::V4)
        .collect::<Vec<_>>();
    let mut service = ServiceInfo::new(
        SERVICE_TYPE,
        &name,
        &hostname,
        ips.as_slice(),
        port,
        &properties[..],
    )
    .map_err(|_| ())?;
    // Advertise exactly the addresses for which an eligible listener was
    // successfully bound. The daemon must not auto-discover a different IP.
    service.set_interfaces(
        addresses
            .iter()
            .copied()
            .map(|address| IfKind::Addr(IpAddr::V4(address)))
            .collect(),
    );
    Ok(service)
}

pub(crate) struct Advertiser {
    daemon: Option<ServiceDaemon>,
    fullname: String,
    monitor_stop: Arc<AtomicBool>,
    monitor_join: Option<thread::JoinHandle<()>>,
}

impl Advertiser {
    pub(crate) fn start(
        port: u16,
        instance_id: &str,
        addresses: Vec<Ipv4Addr>,
        equipment: &crate::remote::Equipment,
    ) -> Result<Self, ()> {
        let service = descriptor(port, instance_id, &addresses, equipment)?;
        let fullname = service.get_fullname().to_owned();
        let daemon = ServiceDaemon::new().map_err(|_| ())?;
        let _ = daemon.disable_interface(IfKind::IPv6);
        let monitor_stop = Arc::new(AtomicBool::new(false));
        let monitor_join = daemon.monitor().ok().and_then(|events| {
            let stop = monitor_stop.clone();
            thread::Builder::new()
                .name("sonante-remote-mdns".into())
                .spawn(move || {
                    while !stop.load(Ordering::Acquire) {
                        match events.recv_timeout(Duration::from_millis(250)) {
                            Ok(DaemonEvent::Error(_)) => {
                                eprintln!("[Remote] discovery=unavailable");
                            }
                            Ok(_) => {}
                            Err(mdns_sd::RecvTimeoutError::Timeout) => {}
                            Err(mdns_sd::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                })
                .ok()
        });
        if daemon.register(service).is_err() {
            let _ = daemon.shutdown();
            monitor_stop.store(true, Ordering::Release);
            if let Some(join) = monitor_join {
                let _ = join.join();
            }
            return Err(());
        }
        Ok(Self {
            daemon: Some(daemon),
            fullname,
            monitor_stop,
            monitor_join,
        })
    }

    pub(crate) fn update(&self, port: u16, instance_id: &str, addresses: &[Ipv4Addr], equipment: &crate::remote::Equipment) -> Result<(), ()> {
        let service = descriptor(port, instance_id, addresses, equipment)?;
        self.daemon.as_ref().ok_or(())?.register(service).map_err(|_| ())
    }

    pub(crate) fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.monitor_stop.store(true, Ordering::Release);
        let Some(daemon) = self.daemon.take() else {
            return;
        };
        if let Ok(done) = daemon.unregister(&self.fullname) {
            let _ = done.recv_timeout(Duration::from_secs(1));
        }
        if let Ok(done) = daemon.shutdown() {
            let _ = done.recv_timeout(Duration::from_secs(1));
        }
        if let Some(join) = self.monitor_join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_advertises_only_public_connection_metadata() {
        let id = "0123456789abcdef0123456789abcdef";
        let address = Ipv4Addr::new(192, 168, 50, 10);
        let service = descriptor(8787, id, &[address], &crate::remote::Equipment::default()).unwrap();
        assert_eq!(service.get_type(), SERVICE_TYPE);
        assert_eq!(service.get_port(), 8787);
        assert_eq!(service.get_property_val_str("protocol"), Some("1"));
        assert_eq!(service.get_property_val_str("instance_id"), Some(id));
        // Default name: the computer name depends on the machine running the test.
        let name = service.get_property_val_str("name").unwrap();
        assert!(name.starts_with("Sonante \u{b7} ") && name.ends_with("\u{b7} 012345"), "{name}");
        assert!(name.chars().count() <= 48 && !name.contains('/'));
        assert_eq!(service.get_properties().len(), 4);
        assert!(service.get_hostname().contains(id));
        assert_eq!(service.get_addresses_v4(), [address].iter().collect());
        assert!(!service.is_addr_auto());
    }

    #[test]
    fn descriptor_rename_keeps_dns_identity_and_advertises_appliance() {
        let id = "0123456789abcdef0123456789abcdef";
        let addresses = [Ipv4Addr::new(192, 168, 50, 10)];
        let original = descriptor(8787, id, &addresses, &crate::remote::Equipment::default()).unwrap();
        let renamed = descriptor(8787, id, &addresses, &crate::remote::Equipment {
            name: Some("Sonante — Sala".into()),
            mode: Some(crate::remote::InterfaceMode::Appliance),
        }).unwrap();
        assert_eq!(original.get_fullname(), renamed.get_fullname());
        assert_eq!(original.get_hostname(), renamed.get_hostname());
        assert_eq!(renamed.get_property_val_str("instance_id"), Some(id));
        assert_eq!(renamed.get_property_val_str("name"), Some("Sonante — Sala"));
        assert_eq!(renamed.get_property_val_str("mode"), Some("appliance"));
    }

    #[test]
    fn descriptor_rejects_invalid_identity_or_port() {
        assert!(descriptor(8787, "not-a-server-id", &[Ipv4Addr::new(192, 168, 1, 2)], &crate::remote::Equipment::default()).is_err());
        assert!(descriptor(80, "0123456789abcdef0123456789abcdef", &[Ipv4Addr::new(192, 168, 1, 2)], &crate::remote::Equipment::default()).is_err());
        assert!(descriptor(8787, "0123456789abcdef0123456789abcdef", &[], &crate::remote::Equipment::default()).is_err());
        assert!(descriptor(8787, "0123456789abcdef0123456789abcdef", &[Ipv4Addr::new(203, 0, 113, 2)], &crate::remote::Equipment::default()).is_err());
    }
}
