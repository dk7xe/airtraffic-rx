use std::path::PathBuf;

use adsb::{decode::decode, demod::Demodulator};
use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use sdr_core::{read_full, Config, FileSource, IqSource};

#[derive(Parser)]
#[command(name = "adsl-rx", about = "ADS-B / OGN / ADS-L Empfänger")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// ADS-B aus einer mit `rtl_sdr -f 1090000000 -s 2000000` aufgezeichneten Datei dekodieren
    DecodeFile { path: PathBuf },
    /// Konfigurationsdatei prüfen
    CheckConfig { path: PathBuf },
    /// Live-Empfang vom ADS-B-Dongle (Build mit `--features rtlsdr`)
    Run {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
    },
}

fn main() -> Result<()> {
    env_logger::init();
    match Cli::parse().cmd {
        Cmd::DecodeFile { path } => decode_file(path),
        Cmd::Run { config } => run(config),
        Cmd::CheckConfig { path } => {
            let cfg = Config::load(&path).map_err(|e| anyhow!("{e}"))?;
            println!("{cfg:#?}");
            Ok(())
        }
    }
}

#[cfg(not(feature = "rtlsdr"))]
fn run(_config: PathBuf) -> Result<()> {
    Err(anyhow!(
        "Ohne Hardware-Unterstützung gebaut: `cargo build --release --features rtlsdr`"
    ))
}

#[cfg(feature = "rtlsdr")]
fn run(config: PathBuf) -> Result<()> {
    use sdr_core::rtlsdr::RtlSdrSource;

    let cfg = Config::load(&config).map_err(|e| anyhow!("{e}"))?;
    if cfg.ogn.is_some() {
        log::warn!("[ogn] ist konfiguriert, aber OGN/ADS-L-Empfang ist noch nicht implementiert");
    }
    let adsb_cfg = cfg
        .adsb
        .ok_or_else(|| anyhow!("Abschnitt [adsb] fehlt in {}", config.display()))?;
    let mut src = RtlSdrSource::open(&adsb_cfg)?;
    log::info!(
        "ADS-B-Dongle '{}' geöffnet: {} Hz, {} S/s",
        adsb_cfg.serial,
        adsb_cfg.center_hz,
        adsb_cfg.sample_rate
    );
    process_stream(&mut src)
}

fn decode_file(path: PathBuf) -> Result<()> {
    let mut src = FileSource::open(path)?;
    process_stream(&mut src)
}

/// Liest IQ-Daten bis zum Ende (Datei) bzw. unbegrenzt (Dongle) und gibt Nachrichten aus.
fn process_stream(src: &mut dyn IqSource) -> Result<()> {
    let mut demod = Demodulator::new();
    let mut buf = vec![0u8; 1 << 18]; // gerade Größe, damit IQ-Paare ausgerichtet bleiben
    let mut frames = Vec::new();
    let mut count = 0u64;

    loop {
        let n = read_full(src, &mut buf)?;
        if n == 0 {
            break;
        }
        frames.clear();
        demod.process(&buf[..n & !1], &mut frames);
        for f in &frames {
            if let Some(msg) = decode(&f.data) {
                count += 1;
                println!("{:>12}  {msg}", f.sample_pos);
            }
        }
    }
    eprintln!("{count} Nachrichten dekodiert");
    Ok(())
}
