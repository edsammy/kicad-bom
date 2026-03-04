use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};

mod bom;
mod mcp;
mod pcbparts;
mod query;
mod schematic_io;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Source {
    /// Search JLCPCB catalog, fall back to DigiKey for misses
    Auto,
    /// Search JLCPCB catalog only
    Jlcpcb,
    /// Search DigiKey only
    Digikey,
}

#[derive(Parser)]
#[command(
    name = "kicad-bom-tool",
    about = "Populate KiCad schematic BOM fields from PCBParts"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Extract BOM from a .kicad_sch file
    Extract {
        /// Input schematic file
        schematic: PathBuf,
        /// Output JSON file (stdout if omitted)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Look up MPNs for BOM entries via PCBParts
    Lookup {
        /// Input BOM JSON file
        bom: PathBuf,
        /// Output resolved BOM JSON file (stdout if omitted)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Part source to search
        #[arg(long, value_enum, default_value_t = Source::Digikey)]
        source: Source,
    },
    /// Apply resolved BOM back to a .kicad_sch file
    Apply {
        /// Input schematic file (modified in-place)
        schematic: PathBuf,
        /// Resolved BOM JSON file
        bom: PathBuf,
    },
    /// Set MPN (and optionally manufacturer) on specific references
    Set {
        /// Input schematic file (modified in-place)
        schematic: PathBuf,
        /// Reference designators (e.g. J4 J5)
        #[arg(required = true, num_args = 1..)]
        references: Vec<String>,
        /// MPN to set
        #[arg(long)]
        mpn: String,
        /// Manufacturer (looked up automatically if omitted)
        #[arg(long)]
        manufacturer: Option<String>,
    },
    /// All-in-one: extract, lookup, and apply
    Populate {
        /// Input schematic file (modified in-place)
        schematic: PathBuf,
        /// Also write the resolved BOM to this file
        #[arg(long)]
        bom_output: Option<PathBuf>,
        /// Part source to search
        #[arg(long, value_enum, default_value_t = Source::Digikey)]
        source: Source,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Extract { schematic, output } => {
            let entries = schematic_io::extract(&schematic)?;
            let json = serde_json::to_string_pretty(&entries)?;
            match output {
                Some(path) => std::fs::write(&path, &json)
                    .with_context(|| format!("writing {}", path.display()))?,
                None => println!("{json}"),
            }
        }
        Command::Lookup {
            bom,
            output,
            source,
        } => {
            let raw = std::fs::read_to_string(&bom)
                .with_context(|| format!("reading {}", bom.display()))?;
            let entries: Vec<bom::BomEntry> = serde_json::from_str(&raw)?;
            let resolved = pcbparts::lookup_all(entries, source).await?;
            let json = serde_json::to_string_pretty(&resolved)?;
            match output {
                Some(path) => std::fs::write(&path, &json)
                    .with_context(|| format!("writing {}", path.display()))?,
                None => println!("{json}"),
            }
        }
        Command::Apply { schematic, bom } => {
            let raw = std::fs::read_to_string(&bom)
                .with_context(|| format!("reading {}", bom.display()))?;
            let entries: Vec<bom::BomEntry> = serde_json::from_str(&raw)?;
            schematic_io::apply(&schematic, &entries)?;
            eprintln!(
                "Applied {} entries to {}",
                entries.len(),
                schematic.display()
            );
        }
        Command::Set {
            schematic,
            references,
            mpn,
            manufacturer,
        } => {
            // Auto-lookup manufacturer if not provided
            let manufacturer = match manufacturer {
                Some(m) => m,
                None => {
                    eprintln!("Looking up manufacturer for {mpn}...");
                    pcbparts::lookup_manufacturer(&mpn)
                        .await
                        .unwrap_or_else(|e| {
                            eprintln!("  warning: manufacturer lookup failed: {e}");
                            String::new()
                        })
                }
            };

            let entries: Vec<bom::BomEntry> = references
                .iter()
                .map(|r| bom::BomEntry {
                    reference: r.clone(),
                    value: None,
                    footprint: None,
                    mpn: Some(mpn.clone()),
                    manufacturer: if manufacturer.is_empty() {
                        None
                    } else {
                        Some(manufacturer.clone())
                    },
                    lcsc: None,
                    digikey_pn: None,
                })
                .collect();

            schematic_io::apply(&schematic, &entries)?;
            for r in &references {
                eprintln!("  {r} -> MPN={mpn}, Manufacturer={manufacturer}");
            }
        }
        Command::Populate {
            schematic,
            bom_output,
            source,
        } => {
            let entries = schematic_io::extract(&schematic)?;
            eprintln!("Extracted {} components", entries.len());

            let resolved = pcbparts::lookup_all(entries, source).await?;

            if let Some(path) = bom_output {
                let json = serde_json::to_string_pretty(&resolved)?;
                std::fs::write(&path, &json)
                    .with_context(|| format!("writing {}", path.display()))?;
                eprintln!("Wrote resolved BOM to {}", path.display());
            }

            schematic_io::apply(&schematic, &resolved)?;
            eprintln!("Populated {}", schematic.display());
        }
    }

    Ok(())
}
