use crate::bom::BomEntry;

/// Extract a recognizable package from a KiCad footprint string.
/// e.g. "Resistor_SMD:R_0603_1608Metric" → "0603"
/// e.g. "Package_QFP:LQFP-64_10x10mm_P0.5mm" → "LQFP-64"
pub fn extract_package(footprint: &str) -> Option<&str> {
    let fp_name = footprint.rsplit(':').next().unwrap_or(footprint);

    for segment in fp_name.split('_') {
        if segment.len() == 4 && segment.chars().all(|c| c.is_ascii_digit()) {
            return Some(segment);
        }
        if segment.contains('-')
            && segment
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_uppercase())
        {
            return Some(segment);
        }
    }
    None
}

/// Build a parametric search query from a BOM entry's value, footprint, and reference.
pub fn build_search_query(entry: &BomEntry) -> Option<String> {
    let value = entry.value.as_deref().unwrap_or("");
    let footprint = entry.footprint.as_deref().unwrap_or("");
    let package = extract_package(footprint).unwrap_or("");

    if value.is_empty() && package.is_empty() {
        return None;
    }

    let mut query = String::new();
    if !value.is_empty() {
        query.push_str(value);
    }
    if !package.is_empty() {
        if !query.is_empty() {
            query.push(' ');
        }
        query.push_str(package);
    }

    let ref_prefix = entry
        .reference
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>();
    let component_type = match ref_prefix.as_str() {
        "R" => Some("resistor"),
        "C" => Some("capacitor"),
        "L" => Some("inductor"),
        _ => None,
    };
    if let Some(ct) = component_type {
        if !query.to_lowercase().contains(ct) {
            query.push(' ');
            query.push_str(ct);
        }
    }

    Some(query)
}

/// For DigiKey direct lookup, just use the value (usually an MPN).
pub fn build_digikey_query(entry: &BomEntry) -> Option<String> {
    entry.value.clone().filter(|v| !v.is_empty())
}

/// Cache key for dedup: components with the same type, value, and footprint share one lookup.
pub fn cache_key(entry: &BomEntry) -> String {
    let prefix = entry
        .reference
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>();
    let value = entry.value.as_deref().unwrap_or("");
    let footprint = entry.footprint.as_deref().unwrap_or("");
    format!("{prefix}|{value}|{footprint}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_package_smd_resistor() {
        assert_eq!(
            extract_package("Resistor_SMD:R_0603_1608Metric"),
            Some("0603")
        );
    }

    #[test]
    fn extract_package_qfp() {
        assert_eq!(
            extract_package("Package_QFP:LQFP-64_10x10mm_P0.5mm"),
            Some("LQFP-64")
        );
    }

    #[test]
    fn query_resistor() {
        let entry = BomEntry {
            reference: "R1".into(),
            value: Some("10k".into()),
            footprint: Some("Resistor_SMD:R_0603_1608Metric".into()),
            mpn: None,
            manufacturer: None,
            lcsc: None,
            digikey_pn: None,
        };
        assert_eq!(build_search_query(&entry), Some("10k 0603 resistor".into()));
    }

    #[test]
    fn query_capacitor() {
        let entry = BomEntry {
            reference: "C1".into(),
            value: Some("100nF".into()),
            footprint: Some("Capacitor_SMD:C_0402_1005Metric".into()),
            mpn: None,
            manufacturer: None,
            lcsc: None,
            digikey_pn: None,
        };
        assert_eq!(
            build_search_query(&entry),
            Some("100nF 0402 capacitor".into())
        );
    }

    #[test]
    fn query_ic_no_type() {
        let entry = BomEntry {
            reference: "U1".into(),
            value: Some("STM32L476RGT6".into()),
            footprint: Some("Package_QFP:LQFP-64_10x10mm_P0.5mm".into()),
            mpn: None,
            manufacturer: None,
            lcsc: None,
            digikey_pn: None,
        };
        assert_eq!(
            build_search_query(&entry),
            Some("STM32L476RGT6 LQFP-64".into())
        );
    }

    #[test]
    fn query_empty() {
        let entry = BomEntry {
            reference: "X1".into(),
            value: None,
            footprint: None,
            mpn: None,
            manufacturer: None,
            lcsc: None,
            digikey_pn: None,
        };
        assert_eq!(build_search_query(&entry), None);
    }

    #[test]
    fn digikey_query_uses_value() {
        let entry = BomEntry {
            reference: "U1".into(),
            value: Some("STM32L476RGT6".into()),
            footprint: Some("Package_QFP:LQFP-64_10x10mm_P0.5mm".into()),
            mpn: None,
            manufacturer: None,
            lcsc: None,
            digikey_pn: None,
        };
        assert_eq!(build_digikey_query(&entry), Some("STM32L476RGT6".into()));
    }
}
