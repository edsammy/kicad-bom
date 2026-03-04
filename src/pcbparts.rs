use std::collections::HashMap;

use anyhow::Result;

use crate::bom::BomEntry;
use crate::mcp;
use crate::query;
use crate::Source;

/// Brands widely stocked at DigiKey (prefer these over JLCPCB house brands).
const GLOBAL_BRANDS: &[&str] = &[
    "yageo",
    "samsung",
    "murata",
    "vishay",
    "panasonic",
    "tdk",
    "kemet",
    "te connectivity",
    "wurth",
    "bourns",
    "rohm",
    "nexperia",
    "onsemi",
    "texas instruments",
    "stmicroelectronics",
    "microchip",
    "analog devices",
    "infineon",
    "nxp",
];

#[derive(Clone)]
struct PartMatch {
    mpn: String,
    manufacturer: String,
    lcsc: Option<String>,
    digikey_pn: Option<String>,
}

// ---------------------------------------------------------------------------
// Backend searches
// ---------------------------------------------------------------------------

async fn jlc_search(
    client: &reqwest::Client,
    query: &str,
    for_digikey: bool,
) -> Result<Option<PartMatch>> {
    let limit = if for_digikey { 10 } else { 3 };
    let data = mcp::call(
        client,
        "jlc_search",
        serde_json::json!({
            "query": query,
            "limit": limit,
            "prefer_no_fee": !for_digikey,
        }),
    )
    .await?;

    let results = data
        .get("results")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let pick = if for_digikey {
        results
            .iter()
            .find(|r| {
                r.get("manufacturer")
                    .and_then(|v| v.as_str())
                    .map(|m| GLOBAL_BRANDS.iter().any(|b| m.to_lowercase().contains(b)))
                    .unwrap_or(false)
            })
            .or(results.first())
    } else {
        results.first()
    };

    match pick {
        Some(best) => parse_jlc_result(best),
        None => Ok(None),
    }
}

fn parse_jlc_result(val: &serde_json::Value) -> Result<Option<PartMatch>> {
    let mpn = val
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    if mpn.is_empty() {
        return Ok(None);
    }
    Ok(Some(PartMatch {
        mpn,
        manufacturer: val
            .get("manufacturer")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        lcsc: val.get("lcsc").and_then(|v| v.as_str()).map(String::from),
        digikey_pn: None,
    }))
}

async fn digikey_search(client: &reqwest::Client, mpn: &str) -> Result<Option<PartMatch>> {
    let data = mcp::call(
        client,
        "digikey_get_part",
        serde_json::json!({ "product_number": mpn }),
    )
    .await?;

    let best = data
        .get("results")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first());

    let Some(best) = best else {
        return Ok(None);
    };

    let mpn = best
        .get("mfr_part_number")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    if mpn.is_empty() {
        return Ok(None);
    }
    Ok(Some(PartMatch {
        mpn,
        manufacturer: best
            .get("manufacturer")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        lcsc: None,
        digikey_pn: best
            .get("part_number")
            .and_then(|v| v.as_str())
            .map(String::from),
    }))
}

// ---------------------------------------------------------------------------
// Resolution logic
// ---------------------------------------------------------------------------

async fn resolve_one(
    client: &reqwest::Client,
    entry: &BomEntry,
    source: Source,
) -> Option<PartMatch> {
    match source {
        Source::Jlcpcb => resolve_jlcpcb(client, entry).await,
        Source::Digikey => resolve_digikey(client, entry).await,
        Source::Auto => resolve_auto(client, entry).await,
    }
}

async fn resolve_jlcpcb(client: &reqwest::Client, entry: &BomEntry) -> Option<PartMatch> {
    let query = query::build_search_query(entry)?;
    eprintln!("  searching JLCPCB: {query}");
    match jlc_search(client, &query, false).await {
        Ok(Some(m)) => {
            eprintln!(
                "    -> {} by {} (LCSC: {})",
                m.mpn,
                m.manufacturer,
                m.lcsc.as_deref().unwrap_or("—"),
            );
            Some(m)
        }
        Ok(None) => {
            eprintln!("    -> no results");
            None
        }
        Err(e) => {
            eprintln!("    -> error: {e}");
            None
        }
    }
}

async fn resolve_digikey(client: &reqwest::Client, entry: &BomEntry) -> Option<PartMatch> {
    let query = query::build_search_query(entry)?;
    eprintln!("  searching: {query}");

    // Find MPN via JLCPCB parametric search, then cross-ref on DigiKey
    let mpn = match jlc_search(client, &query, true).await {
        Ok(Some(m)) => {
            eprintln!("    found MPN: {}", m.mpn);
            m.mpn
        }
        Ok(None) => entry.value.clone().unwrap_or_default(),
        Err(e) => {
            eprintln!("    -> search error: {e}");
            entry.value.clone().unwrap_or_default()
        }
    };

    if mpn.is_empty() {
        eprintln!("    -> no MPN to look up");
        return None;
    }

    tokio::time::sleep(mcp::REQUEST_DELAY).await;
    eprintln!("    DigiKey lookup: {mpn}");
    match digikey_search(client, &mpn).await {
        Ok(Some(m)) => {
            eprintln!(
                "    -> {} by {} (DK: {})",
                m.mpn,
                m.manufacturer,
                m.digikey_pn.as_deref().unwrap_or("—"),
            );
            Some(m)
        }
        Ok(None) => {
            eprintln!("    -> not found on DigiKey");
            None
        }
        Err(e) => {
            eprintln!("    -> DigiKey error: {e}");
            None
        }
    }
}

async fn resolve_auto(client: &reqwest::Client, entry: &BomEntry) -> Option<PartMatch> {
    if let Some(query) = query::build_search_query(entry) {
        eprintln!("  searching JLCPCB: {query}");
        match jlc_search(client, &query, false).await {
            Ok(Some(m)) => {
                eprintln!(
                    "    -> {} by {} (LCSC: {})",
                    m.mpn,
                    m.manufacturer,
                    m.lcsc.as_deref().unwrap_or("—"),
                );
                return Some(m);
            }
            Ok(None) => eprintln!("    -> no JLCPCB results"),
            Err(e) => eprintln!("    -> JLCPCB error: {e}"),
        }
    }

    if let Some(query) = query::build_digikey_query(entry) {
        tokio::time::sleep(mcp::REQUEST_DELAY).await;
        eprintln!("  DigiKey fallback: {query}");
        match digikey_search(client, &query).await {
            Ok(Some(m)) => {
                eprintln!(
                    "    -> {} by {} (DK: {})",
                    m.mpn,
                    m.manufacturer,
                    m.digikey_pn.as_deref().unwrap_or("—"),
                );
                return Some(m);
            }
            Ok(None) => eprintln!("    -> no DigiKey results"),
            Err(e) => eprintln!("    -> DigiKey error: {e}"),
        }
    }

    None
}

fn apply_match(entry: &mut BomEntry, m: &PartMatch) {
    entry.mpn = Some(m.mpn.clone());
    entry.manufacturer = Some(m.manufacturer.clone());
    if let Some(lcsc) = &m.lcsc {
        entry.lcsc = Some(lcsc.clone());
    }
    if let Some(dk) = &m.digikey_pn {
        entry.digikey_pn = Some(dk.clone());
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Look up the manufacturer for a given MPN (tries Mouser, then JLCPCB).
pub async fn lookup_manufacturer(mpn: &str) -> Result<String> {
    let client = reqwest::Client::new();

    let data = mcp::call(
        &client,
        "mouser_get_part",
        serde_json::json!({ "part_number": mpn }),
    )
    .await;

    if let Ok(data) = data {
        if let Some(mfr) = data
            .get("results")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("manufacturer"))
            .and_then(|v| v.as_str())
        {
            if !mfr.is_empty() {
                return Ok(mfr.to_string());
            }
        }
    }

    if let Ok(Some(m)) = jlc_search(&client, mpn, false).await {
        if !m.manufacturer.is_empty() {
            return Ok(m.manufacturer);
        }
    }

    Ok(String::new())
}

/// Look up MPN/manufacturer for all BOM entries that are missing them.
///
/// Deduplicates by (ref_prefix, value, footprint) so identical components
/// share one API call.
pub async fn lookup_all(entries: Vec<BomEntry>, source: Source) -> Result<Vec<BomEntry>> {
    let client = reqwest::Client::new();
    let mut cache: HashMap<String, Option<PartMatch>> = HashMap::new();
    let mut resolved = Vec::with_capacity(entries.len());

    for mut entry in entries {
        if entry.mpn.is_some() {
            resolved.push(entry);
            continue;
        }

        let key = query::cache_key(&entry);

        let (cached, is_cache_hit) = if let Some(existing) = cache.get(&key) {
            (existing.clone(), true)
        } else {
            if !cache.is_empty() {
                tokio::time::sleep(mcp::REQUEST_DELAY).await;
            }
            eprintln!("{} ({})", entry.reference, key.replace('|', " / "));
            let result = resolve_one(&client, &entry, source).await;
            cache.insert(key.clone(), result.clone());
            (result, false)
        };

        if let Some(m) = cached {
            if is_cache_hit {
                eprintln!(
                    "  {} — reusing {} (same value/footprint)",
                    entry.reference, m.mpn
                );
            }
            apply_match(&mut entry, &m);
        }

        resolved.push(entry);
    }

    let unique_lookups = cache.len();
    let total = resolved.len();
    if unique_lookups < total {
        eprintln!("Done: {total} components, {unique_lookups} unique lookups");
    }

    Ok(resolved)
}
