use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::collections::HashMap;

use crate::control::messages::ControlMessage;
use crate::domain::error::GemaCastError;
use crate::domain::types::{DeviceId, TransportType};

/// Build an RFC 1035 compliant DNS label (1..=63 ASCII bytes) from a device ID.
/// PC device IDs use `PC_<64-hex>` (67 bytes), which would otherwise fail mDNS
/// hostname validation (`ServiceInfo::new`) when used verbatim as `<id>.local.`.
fn mdns_instance_label(device_id: &str) -> String {
    let sanitized: String = device_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    if sanitized.is_empty() {
        "gemacast".to_string()
    } else {
        sanitized
    }
}

pub struct MdnsBroadcaster {
    _daemon: ServiceDaemon,
}

impl MdnsBroadcaster {
    pub fn new(device_id: DeviceId, device_name: String, port: u16) -> Result<Self, GemaCastError> {
        let daemon = ServiceDaemon::new().map_err(|e| {
            GemaCastError::Network(crate::domain::error::NetworkError::MdnsRegisterFailed(e))
        })?;

        let service_type = "_gemacast._tcp.local.";
        // Keep DNS instance & hostname labels within the 63-byte RFC 1035 limit;
        // the full device_id is carried in TXT properties.
        let instance_name = mdns_instance_label(&device_id.0);

        // Must be unique per device. We'll use <label>.local.
        let hostname = format!("{}.local.", instance_name);

        let mut properties = HashMap::new();
        properties.insert("device_id".to_string(), device_id.0.clone());
        properties.insert("device_name".to_string(), device_name);

        // We use 0.0.0.0 so that mdns-sd binds to all local interfaces automatically.
        let my_ip = "0.0.0.0";

        let service_info = ServiceInfo::new(
            service_type,
            &instance_name,
            &hostname,
            my_ip,
            port,
            Some(properties),
        )
        .map_err(|_| {
            // ServiceInfo::new only fails if the service type or instance name is invalid.
            GemaCastError::Network(crate::domain::error::NetworkError::MdnsRegisterFailed(
                mdns_sd::Error::Again,
            )) // fallback map
        })?;

        daemon.register(service_info).map_err(|e| {
            GemaCastError::Network(crate::domain::error::NetworkError::MdnsRegisterFailed(e))
        })?;

        Ok(Self { _daemon: daemon })
    }
}

pub struct MdnsListener;

impl MdnsListener {
    pub async fn run(
        incoming_message_tx: tokio::sync::mpsc::Sender<(ControlMessage, std::net::SocketAddr)>,
    ) -> Result<(), GemaCastError> {
        let daemon = ServiceDaemon::new().map_err(|e| {
            GemaCastError::Network(crate::domain::error::NetworkError::MdnsRegisterFailed(e))
        })?;
        let receiver = daemon.browse("_gemacast._tcp.local.").map_err(|e| {
            GemaCastError::Network(crate::domain::error::NetworkError::MdnsRegisterFailed(e))
        })?;
        let mut fullname_to_device_id: HashMap<String, String> = HashMap::new();

        while let Ok(event) = receiver.recv_async().await {
            match event {
                ServiceEvent::ServiceResolved(info) => {
                    let props = info.get_properties();
                    let device_id_str = props
                        .get_property_val_str("device_id")
                        .unwrap_or_default()
                        .to_string();
                    let device_name = props
                        .get_property_val_str("device_name")
                        .unwrap_or_default()
                        .to_string();

                    if device_id_str.is_empty() || device_name.is_empty() {
                        continue;
                    }

                    fullname_to_device_id
                        .insert(info.get_fullname().to_string(), device_id_str.clone());

                    let addrs = info.get_addresses();
                    if let Some(ip) = addrs.iter().next()
                        && let Ok(addr_ip) = ip.to_string().parse::<std::net::IpAddr>()
                    {
                        let addr = std::net::SocketAddr::new(addr_ip, info.get_port());
                        let msg = ControlMessage::Presence {
                            device_id: DeviceId(device_id_str),
                            streamer_name: device_name,
                            is_offline: false,
                            transport: Some(TransportType::Wifi),
                        };

                        // Propagate it into the existing listener pipeline
                        let _ = incoming_message_tx.send((msg, addr)).await;
                    }
                }
                ServiceEvent::ServiceRemoved(service_type, fullname) => {
                    let device_id_str =
                        fullname_to_device_id.remove(&fullname).unwrap_or_else(|| {
                            fullname
                                .strip_suffix(&format!(".{}", service_type))
                                .unwrap_or(&fullname)
                                .to_string()
                        });

                    // We don't have the IP address anymore, so we construct a dummy one for the channel
                    // The frontend only cares about device_id for offline updates anyway
                    let dummy_addr = std::net::SocketAddr::new(
                        std::net::IpAddr::V4(std::net::Ipv4Addr::new(0, 0, 0, 0)),
                        0,
                    );

                    let msg = ControlMessage::Presence {
                        device_id: DeviceId(device_id_str),
                        streamer_name: "Offline".to_string(), // Frontend doesn't care
                        is_offline: true,
                        transport: Some(TransportType::Wifi),
                    };

                    let _ = incoming_message_tx.send((msg, dummy_addr)).await;
                }
                _ => {}
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mdns_label_clamps_67_byte_pc_device_id_within_dns_limit() {
        let long_pc_id = format!("PC_{}", "a".repeat(64));
        assert_eq!(long_pc_id.len(), 67);
        let label = mdns_instance_label(&long_pc_id);
        assert!(label.len() <= 63);
        assert!(label.starts_with("PC_"));

        let hostname = format!("{label}.local.");
        let mut props = HashMap::new();
        props.insert("device_id".to_string(), long_pc_id);
        props.insert("device_name".to_string(), "Usika".to_string());
        let info = ServiceInfo::new(
            "_gemacast._tcp.local.",
            &label,
            &hostname,
            "0.0.0.0",
            23556,
            Some(props),
        );
        assert!(info.is_ok(), "ServiceInfo::new must accept clamped label");
    }
}
