use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BomEntry {
    pub reference: String,
    pub value: Option<String>,
    pub footprint: Option<String>,
    pub mpn: Option<String>,
    pub manufacturer: Option<String>,
    pub lcsc: Option<String>,
    pub digikey_pn: Option<String>,
}
