# kicad-bom-tool

Populate KiCad schematic BOM fields (MPN, Manufacturer) from distributor catalogs via [PCBParts](https://pcbparts.dev/).

Reads `.kicad_sch` files (including hierarchical sub-sheets), looks up parts, and writes back. Deduplicates identical components so large boards don't hit API rate limits.

## Install

Requires [kiutils-rs](https://github.com/kiforge/kiutils-rs) as a sibling directory.

```bash
cargo install --path .
```

## Usage

```bash
# Populate entire schematic (default: DigiKey cross-ref)
kicad-bom-tool populate board.kicad_sch

# Set specific parts manually (manufacturer auto-looked up)
kicad-bom-tool set board.kicad_sch J4 J5 --mpn XF3M-2215-1B

# Extract BOM to JSON
kicad-bom-tool extract board.kicad_sch -o bom.json

# Step-by-step: lookup then apply
kicad-bom-tool lookup bom.json -o resolved.json
kicad-bom-tool apply board.kicad_sch resolved.json
```

Use `--source jlcpcb` or `--source auto` to change lookup backend. See `--help` for details.

## Development

```bash
cargo test
cargo fmt --all
cargo clippy --all-targets -- -D warnings
```

## License

MIT
