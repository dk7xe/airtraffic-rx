//! Eigene IP-Adresse und Internet-Erreichbarkeit.

use crate::Shared;
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::process::Command;
use std::thread;
use std::time::Duration;

/// Lokale IP der Schnittstelle mit Standardroute (UDP-`connect` sendet keine Pakete).
fn local_ip() -> Option<String> {
    let routed = UdpSocket::bind("0.0.0.0:0").ok().and_then(|s| {
        s.connect("1.1.1.1:53").ok()?;
        Some(s.local_addr().ok()?.ip().to_string())
    });
    routed.or_else(|| {
        // Ohne Standardroute (nur LAN): erste Adresse von `hostname -I`.
        let out = Command::new("hostname").arg("-I").output().ok()?;
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .next()
            .map(str::to_string)
    })
}

/// TCP-Verbindungsaufbau zu einem öffentlichen Server als Internet-Test.
fn internet_reachable() -> bool {
    let target = SocketAddr::from(([1, 1, 1, 1], 443));
    TcpStream::connect_timeout(&target, Duration::from_secs(3)).is_ok()
}

pub fn spawn(shared: Shared) {
    thread::spawn(move || loop {
        let ip = local_ip();
        let internet = internet_reachable();
        {
            let mut s = shared.lock().unwrap();
            s.ip = ip;
            s.internet = Some(internet);
        }
        thread::sleep(Duration::from_secs(15));
    });
}
