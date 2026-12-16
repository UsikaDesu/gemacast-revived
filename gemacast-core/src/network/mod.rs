//! Network utilities, port definitions, and ADB transport support.

pub mod adb;
mod classification;
mod interfaces;
mod link;
pub mod ports;
mod profile;

pub use crate::discovery::{PresenceBroadcaster, PresenceListener};
pub use crate::domain::types::{ConnectionModes, get_available_connection_modes};
pub use classification::{InterfaceCapabilities, InterfaceClassifier};
pub use interfaces::NetworkInterfaces;
pub use link::NetworkLinkDetector;
pub use ports::Ports;
pub use profile::{NetworkProfileCategory, NetworkProfileInfo, detect_network_profile};
