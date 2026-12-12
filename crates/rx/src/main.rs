use std::path::PathBuf;

use adsb::{decode::decode, demod::Demodulator};
use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use sdr_core::{read_full, Config, FileSource};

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
}

fn main() -> Result<()> {
    env_logger::init();
    match Cli::parse().cmd {
        Cmd::DecodeFile { path } => decode_file(path),
        Cmd::CheckConfig { path } => {
            let cfg = Config::load(&path).map_err(|e| anyhow!("{e}"))?;
            println!("{cfg:#?}");
            Ok(())
        }
    }
}

fn decode_file(path: PathBuf) -> Result<()> {
    let mut src = FileSource::open(path)?;
    let mut demod = Demodulator::new();
    let mut buf = vec![0u8; 1 << 18]; // gerade Größe, damit IQ-Paare ausgerichtet bleiben
    let mut frames = Vec::new();
    let mut count = 0u64;

    loop {
        let n = read_full(&mut src, &mut buf)?;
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
