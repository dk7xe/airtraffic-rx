//! Eigene IP-Adresse und Internet-Erreichbarkeit.

use crate::{Client, Shared};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::process::Command;
use std::thread;
use std::time::Duration;

/// Lokale IP der Schnittstelle mit Standardroute (UDP-`connect` sendet keine Pakete).
/// Ohne Standardroute: erste passende Adresse von `hostname -I`.
fn local_ip(v6: bool) -> Option<String> {
    let (bind, target) = if v6 {
        ("[::]:0", "[2606:4700:4700::1111]:53")
    } else {
        ("0.0.0.0:0", "1.1.1.1:53")
    };
    let routed = UdpSocket::bind(bind).ok().and_then(|s| {
        s.connect(target).ok()?;
        Some(s.local_addr().ok()?.ip().to_string())
    });
    routed.or_else(|| {
        let out = Command::new("hostname").arg("-I").output().ok()?;
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .find(|a| a.contains(':') == v6)
            .map(str::to_string)
    })
}

/// Link-lokale IPv6-Adresse (fe80::) als Ersatz, wenn es keine globale gibt.
fn link_local_ipv6() -> Option<String> {
    let table = std::fs::read_to_string("/proc/net/if_inet6").ok()?;
    table.lines().find_map(|line| {
        // Felder: Adresse, Index, Präfixlänge, Scope (20 = link), Flags, Name
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 6 || f[3] != "20" {
            return None;
        }
        let addr = u128::from_str_radix(f[0], 16).ok()?;
        Some(std::net::Ipv6Addr::from(addr).to_string())
    })
}

fn hostname() -> Option<String> {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").ok()?;
    Some(name.trim().to_string())
}

/// TCP-Verbindungsaufbau zu einem öffentlichen Server als Internet-Test.
fn internet_reachable() -> bool {
    let target = SocketAddr::from(([1, 1, 1, 1], 443));
    TcpStream::connect_timeout(&target, Duration::from_secs(3)).is_ok()
}

/// (LAN verbunden, WLAN verbunden), aus `/sys/class/net`.
fn link_state() -> (bool, bool) {
    let (mut lan, mut wlan) = (false, false);
    let Ok(interfaces) = std::fs::read_dir("/sys/class/net") else {
        return (lan, wlan);
    };
    for entry in interfaces.flatten() {
        let path = entry.path();
        // Nur echte Hardware (kein lo, Bridge, VPN, ...).
        if !path.join("device").exists() {
            continue;
        }
        let up = std::fs::read_to_string(path.join("operstate")).is_ok_and(|s| s.trim() == "up");
        if path.join("wireless").exists() || path.join("phy80211").exists() {
            wlan |= up;
        } else {
            lan |= up;
        }
    }
    (lan, wlan)
}

/// Bestehende Verbindungen zu `services` (Name, lokaler Port) aus dem Inhalt von
/// `/proc/net/tcp` (IPv4, wie die Dienste selbst).
fn parse_clients(table: &str, services: &[(&'static str, u16)]) -> Vec<Client> {
    // Felder: Nummer, lokale Adresse, Gegenstelle, Zustand (01 = verbunden), ...
    let address = |field: &str| -> Option<SocketAddr> {
        let (ip, port) = field.split_once(':')?;
        // Der Kernel gibt die Adresse als Zahl in der Byte-Reihenfolge der CPU aus.
        let ip = Ipv4Addr::from(u32::from_str_radix(ip, 16).ok()?.to_ne_bytes());
        Some((ip, u16::from_str_radix(port, 16).ok()?).into())
    };
    let mut clients: Vec<Client> = table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.get(3) != Some(&"01") {
                return None;
            }
            let port = address(f[1])?.port();
            let (service, _) = services.iter().find(|(_, p)| *p == port)?;
            Some(Client {
                service,
                address: address(f[2])?,
            })
        })
        .collect();
    clients.sort_by_key(|c| (c.service, c.address));
    clients
}

/// `services`: Name und Port der Dienste, deren Clients angezeigt werden.
pub fn spawn(shared: Shared, services: Vec<(&'static str, u16)>) {
    thread::spawn(move || {
        let mut last_links = (false, false);
        let mut ticks = 0u32;
        loop {
            let links = link_state();
            {
                let mut s = shared.lock().unwrap();
                (s.lan_up, s.wlan_up) = links;
            }
            let clients = std::fs::read_to_string("/proc/net/tcp")
                .map(|table| parse_clients(&table, &services))
                .unwrap_or_default();
            shared.lock().unwrap().clients = clients;
            // Adressen und Internet alle 15 s, sofort nach einem Verbindungswechsel.
            if ticks % 5 == 0 || links != last_links {
                let host = hostname();
                let ipv4 = local_ip(false);
                let ipv6 = local_ip(true).or_else(link_local_ipv6);
                let internet = internet_reachable();
                let mut s = shared.lock().unwrap();
                s.hostname = host;
                s.ipv4 = ipv4;
                s.ipv6 = ipv6;
                s.internet = Some(internet);
            }
            last_links = links;
            ticks = ticks.wrapping_add(1);
            thread::sleep(Duration::from_secs(3));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_established_clients_of_our_services() {
        let line = |local: [u8; 4], lp: u16, peer: [u8; 4], pp: u16, state: &str| {
            format!(
                "  0: {:08X}:{lp:04X} {:08X}:{pp:04X} {state} 00000000:00000000\n",
                u32::from_ne_bytes(local),
                u32::from_ne_bytes(peer)
            )
        };
        let pi = [192, 168, 1, 2];
        let table = [
            "  sl  local_address rem_address   st\n".to_string(),
            line([0, 0, 0, 0], 30003, [0, 0, 0, 0], 0, "0A"), // nur lauschend
            line(pi, 30003, [192, 168, 1, 9], 50000, "01"),
            line(pi, 30005, [192, 168, 1, 8], 40000, "01"),
            line(pi, 22, [192, 168, 1, 7], 40001, "01"), // fremder Dienst
        ]
        .concat();
        let found = parse_clients(&table, &[("SBS", 30003), ("Beast", 30005)]);
        let text: Vec<String> = found
            .iter()
            .map(|c| format!("{} {}", c.service, c.address))
            .collect();
        assert_eq!(text, ["Beast 192.168.1.8:40000", "SBS 192.168.1.9:50000"]);
    }
}
