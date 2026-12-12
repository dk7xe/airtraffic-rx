//! Einfacher TCP-Broadcaster: jeder verbundene Client erhält alle gesendeten Bytes.

use std::io::{self, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone)]
pub struct Broadcaster {
    clients: Arc<Mutex<Vec<TcpStream>>>,
}

impl Broadcaster {
    pub fn listen(port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(("0.0.0.0", port))?;
        let clients = Arc::new(Mutex::new(Vec::new()));
        let accept_clients = clients.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_nodelay(true);
                // Langsame Clients dürfen die Demodulation nicht blockieren.
                let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
                accept_clients.lock().unwrap().push(stream);
            }
        });
        Ok(Self { clients })
    }

    /// Sendet an alle Clients; Clients mit Schreibfehler werden entfernt.
    pub fn send(&self, data: &[u8]) {
        let mut clients = self.clients.lock().unwrap();
        clients.retain_mut(|s| s.write_all(data).is_ok());
    }
}
