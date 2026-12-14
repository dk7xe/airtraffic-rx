//! Ausgabe über den Linux-Framebuffer des TFT (`/dev/fbN`).

use crate::screen::{render, Canvas, HEIGHT, WIDTH};
use crate::Shared;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

struct Framebuffer {
    file: File,
    bytes_per_pixel: usize,
    stride: usize,
}

fn sysfs(name: &str, attr: &str) -> String {
    fs::read_to_string(format!("/sys/class/graphics/{name}/{attr}"))
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Sucht den Framebuffer des PiTFT anhand des Treibernamens.
fn find_tft() -> Option<PathBuf> {
    for entry in fs::read_dir("/sys/class/graphics").ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let driver = sysfs(&name, "name").to_lowercase();
        if ["ili93", "mi0283qt", "mipi"].iter().any(|d| driver.contains(d)) {
            return Some(PathBuf::from("/dev").join(name));
        }
    }
    None
}

impl Framebuffer {
    fn open(device: Option<&str>) -> io::Result<Self> {
        let path = device
            .map(PathBuf::from)
            .or_else(find_tft)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "kein TFT-Framebuffer"))?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let size = sysfs(&name, "virtual_size");
        let bits: usize = sysfs(&name, "bits_per_pixel").parse().unwrap_or(0);
        if size != format!("{WIDTH},{HEIGHT}") || (bits != 16 && bits != 32) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("{}: {size} mit {bits} bpp nicht unterstützt", path.display()),
            ));
        }
        let stride = sysfs(&name, "stride").parse().unwrap_or(WIDTH * bits / 8);
        Ok(Self {
            file: OpenOptions::new().write(true).open(path)?,
            bytes_per_pixel: bits / 8,
            stride,
        })
    }

    fn show(&mut self, canvas: &Canvas) -> io::Result<()> {
        let mut out = vec![0u8; self.stride * HEIGHT];
        for (y, row) in canvas.pixels.chunks_exact(WIDTH).enumerate() {
            for (x, &p) in row.iter().enumerate() {
                let at = y * self.stride + x * self.bytes_per_pixel;
                if self.bytes_per_pixel == 2 {
                    out[at..at + 2].copy_from_slice(&p.to_le_bytes());
                } else {
                    // RGB565 -> XRGB8888
                    let r = ((p >> 11) & 0x1F) as u32 * 255 / 31;
                    let g = ((p >> 5) & 0x3F) as u32 * 255 / 63;
                    let b = (p & 0x1F) as u32 * 255 / 31;
                    out[at..at + 4].copy_from_slice(&((r << 16) | (g << 8) | b).to_le_bytes());
                }
            }
        }
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&out)
    }
}

/// Aktualisiert das Display jede Sekunde in einem eigenen Thread.
pub fn spawn(shared: Shared, device: Option<String>) {
    thread::spawn(move || {
        let mut canvas = Canvas {
            pixels: vec![0; WIDTH * HEIGHT],
        };
        let mut warned = false;
        loop {
            match Framebuffer::open(device.as_deref()) {
                Ok(mut fb) => {
                    warned = false;
                    loop {
                        let status = shared.lock().unwrap().clone();
                        render(&status, Instant::now(), &mut canvas);
                        if let Err(e) = fb.show(&canvas) {
                            log::warn!("Display: {e}");
                            break;
                        }
                        thread::sleep(Duration::from_secs(1));
                    }
                }
                Err(e) => {
                    if !warned {
                        log::warn!("Display: {e}");
                        warned = true;
                    }
                }
            }
            thread::sleep(Duration::from_secs(5));
        }
    });
}
