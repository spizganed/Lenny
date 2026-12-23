//! Being found: local addresses for the QR code, the answer to discovery.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::Duration;

use lenny_proto::PROBE;
use lenny_proto::link::Link;

use crate::engine::Shared;

/// Parts of the names of adapters that a phone cannot reach.
const VIRTUAL: &[&str] = &[
    "docker",
    "veth",
    "br-",
    "virbr",
    "vnet",
    "lxc",
    "lxd",
    "podman",
    "cni",
    "flannel",
    "vmnet",
    "vmware",
    "vbox",
    "virtualbox",
    "vethernet",
    "hyper-v",
    "wsl",
    "tun",
    "tap",
    "wg",
    "wireguard",
    "tailscale",
    "zt",
    "zerotier",
    "ppp",
    "vpn",
    "nordlynx",
    "proton",
    "mullvad",
    "hamachi",
    "radmin",
    "loopback",
];

/// Best first: the way to the internet, then others as USB tethering.
pub fn addresses() -> Vec<IpAddr> {
    // Connecting UDP sends nothing, it only picks the adapter.
    let main = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").and_then(|()| s.local_addr()))
        .map(|a| a.ip())
        .ok();
    let mut found: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.is_oper_up() && reachable(&i.name, i.ip()))
        .map(|i| i.ip())
        .collect();
    found.sort_by_key(|ip| (Some(*ip) != main, *ip));
    found.dedup();
    // More would only make the QR code hard to scan.
    found.truncate(4);
    found
}

fn reachable(name: &str, ip: IpAddr) -> bool {
    let IpAddr::V4(v4) = ip else { return false };
    let name = name.to_lowercase();
    let carrier_grade = v4 & Ipv4Addr::new(255, 192, 0, 0) == Ipv4Addr::new(100, 64, 0, 0);
    !v4.is_loopback() && !v4.is_link_local() && !carrier_grade && !VIRTUAL.iter().any(|v| name.contains(v))
}

/// Answers phones that look for a computer, until the engine stops.
pub fn answer(shared: &Shared, socket: &UdpSocket, port: u16) {
    let link =
        Link { hosts: &[], port, token: None, fingerprint: &shared.identity.fingerprint, name: &shared.name }.to_uri();
    let mut buf = [0; 64];
    while !shared.stopping() {
        if let Ok((n, from)) = socket.recv_from(&mut buf)
            && &buf[..n] == PROBE
        {
            let _ = socket.send_to(link.as_bytes(), from);
        }
        // Not a tool to flood others with, and no busy loop on errors.
        shared.sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_a_phone_can_reach() {
        let ok = |name, ip: &str| reachable(name, ip.parse().unwrap());
        assert!(ok("enp34s0", "192.0.2.1"));
        assert!(ok("Wi-Fi", "192.0.2.2"));
        assert!(ok("usb0", "192.0.2.3"));
        assert!(ok("Ethernet 2", "192.0.2.4"));
        assert!(!ok("lo", "127.0.0.1"));
        assert!(!ok("docker0", "192.0.2.5"));
        assert!(!ok("br-1f2e3d", "192.0.2.6"));
        assert!(!ok("tailscale0", "192.0.2.7"));
        assert!(!ok("vEthernet (WSL)", "192.0.2.8"));
        assert!(!ok("wlan0", "fe80::1"));
    }
}
