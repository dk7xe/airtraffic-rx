//! Eigene IP-Adresse und Internet-Erreichbarkeit.

use crate::Shared;
use std::net::{SocketAddr, TcpStream, UdpSocket};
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

pub fn spawn(shared: Shared) {
    thread::spawn(move || {
        let mut last_links = (false, false);
        let mut ticks = 0u32;
        loop {
            let links = link_state();
            {
                let mut s = shared.lock().unwrap();
                (s.lan_up, s.wlan_up) = links;
            }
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
