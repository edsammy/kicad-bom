use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use kiutils_kicad::SchematicFile;

use crate::bom::BomEntry;

/// Collect all .kicad_sch files in the hierarchy (root + sub-sheets, recursive).
fn collect_schematic_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut visited = HashSet::new();
    let canonical = root
        .canonicalize()
        .with_context(|| format!("resolving {}", root.display()))?;
    collect_recursive(&canonical, &mut files, &mut visited)?;
    Ok(files)
}

fn collect_recursive(
    path: &Path,
    files: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
) -> Result<()> {
    if !visited.insert(path.to_path_buf()) {
        return Ok(()); // already visited (handles circular refs)
    }

    files.push(path.to_path_buf());

    let doc = SchematicFile::read(path).with_context(|| format!("reading {}", path.display()))?;

    let parent_dir = path.parent().unwrap_or(Path::new("."));
    for filename in doc.sheet_filenames() {
        let sub_path = parent_dir.join(&filename);
        if sub_path.exists() {
            let canonical = sub_path
                .canonicalize()
                .with_context(|| format!("resolving {}", sub_path.display()))?;
            collect_recursive(&canonical, files, visited)?;
        } else {
            eprintln!("  warning: sub-sheet not found: {}", sub_path.display());
        }
    }

    Ok(())
}

/// Extract BOM entries from a single .kicad_sch file.
fn extract_single(path: &Path) -> Result<Vec<BomEntry>> {
    let doc = SchematicFile::read(path)
        .with_context(|| format!("reading schematic {}", path.display()))?;

    let symbols = doc.symbol_instances();
    let mut entries = Vec::new();

    for sym in &symbols {
        let Some(reference) = sym.reference.as_deref() else {
            continue;
        };
        if reference.starts_with('#') {
            continue;
        }

        let mpn = sym
            .properties
            .iter()
            .find(|(k, _)| k == "MPN")
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty());

        let manufacturer = sym
            .properties
            .iter()
            .find(|(k, _)| k == "Manufacturer")
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty());

        let lcsc = sym
            .properties
            .iter()
            .find(|(k, _)| k == "LCSC")
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty());

        let digikey_pn = sym
            .properties
            .iter()
            .find(|(k, _)| k == "Digikey_PN")
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty());

        entries.push(BomEntry {
            reference: reference.to_string(),
            value: sym.value.clone(),
            footprint: sym.footprint.clone(),
            mpn,
            manufacturer,
            lcsc,
            digikey_pn,
        });
    }

    Ok(entries)
}

/// Extract BOM entries from a .kicad_sch and all its sub-sheets.
pub fn extract(path: &Path) -> Result<Vec<BomEntry>> {
    let files = collect_schematic_files(path)?;
    if files.len() > 1 {
        eprintln!(
            "Found {} schematic files ({} sub-sheets)",
            files.len(),
            files.len() - 1
        );
    }

    let mut all_entries = Vec::new();
    for file in &files {
        let entries = extract_single(file)?;
        all_entries.extend(entries);
    }

    Ok(all_entries)
}

/// Apply resolved BOM entries back to a .kicad_sch and all its sub-sheets.
pub fn apply(path: &Path, entries: &[BomEntry]) -> Result<()> {
    let files = collect_schematic_files(path)?;

    for file in &files {
        let mut doc = SchematicFile::read(file)
            .with_context(|| format!("reading schematic {}", file.display()))?;

        let mut changed = false;
        for entry in entries {
            if let Some(mpn) = &entry.mpn {
                doc.upsert_symbol_instance_property(&entry.reference, "MPN", mpn);
                changed = true;
            }
            if let Some(mfr) = &entry.manufacturer {
                doc.upsert_symbol_instance_property(&entry.reference, "Manufacturer", mfr);
                changed = true;
            }
        }

        if changed {
            doc.write(file)
                .with_context(|| format!("writing schematic {}", file.display()))?;
        }
    }

    Ok(())
}
