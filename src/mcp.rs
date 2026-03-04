use anyhow::{Context, Result};
use serde::Deserialize;

const MCP_ENDPOINT: &str = "https://pcbparts.dev/mcp";

/// Delay between API calls to stay under 100 req/min limit.
pub const REQUEST_DELAY: std::time::Duration = std::time::Duration::from_millis(650);

#[derive(serde::Serialize)]
struct McpRequest<'a> {
    jsonrpc: &'a str,
    id: u32,
    method: &'a str,
    params: McpParams<'a>,
}

#[derive(serde::Serialize)]
struct McpParams<'a> {
    name: &'a str,
    arguments: serde_json::Value,
}

#[derive(Deserialize)]
struct McpResponse {
    result: Option<McpResult>,
    error: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct McpResult {
    #[serde(rename = "structuredContent")]
    structured_content: Option<serde_json::Value>,
    content: Option<Vec<ContentItem>>,
}

#[derive(Deserialize)]
struct ContentItem {
    text: Option<String>,
}

/// Call a PCBParts MCP tool and return the parsed JSON result.
/// Retries up to 3 times on HTTP 429.
pub async fn call(
    client: &reqwest::Client,
    tool: &str,
    arguments: serde_json::Value,
) -> Result<serde_json::Value> {
    let request = McpRequest {
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: McpParams {
            name: tool,
            arguments: arguments.clone(),
        },
    };

    let mut attempts = 0;
    let body = loop {
        attempts += 1;
        let resp = client
            .post(MCP_ENDPOINT)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(&request)
            .send()
            .await
            .context("PCBParts request failed")?;

        if resp.status() == 429 && attempts <= 3 {
            let wait = std::time::Duration::from_secs(attempts * 2);
            eprintln!("    rate limited, waiting {}s...", wait.as_secs());
            tokio::time::sleep(wait).await;
            continue;
        }

        break resp.text().await?;
    };

    // PCBParts returns SSE — extract the data line
    let json_str = body
        .lines()
        .find(|line| line.starts_with("data: "))
        .map(|line| &line[6..])
        .unwrap_or(&body);

    let mcp_resp: McpResponse = serde_json::from_str(json_str).context("parsing MCP response")?;

    if let Some(err) = mcp_resp.error {
        anyhow::bail!("MCP error: {err}");
    }

    let result = mcp_resp.result.context("missing result")?;

    if let Some(sc) = result.structured_content {
        return Ok(sc);
    }
    if let Some(content) = result.content {
        if let Some(item) = content.first() {
            if let Some(text) = &item.text {
                return serde_json::from_str(text).context("parsing content text");
            }
        }
    }

    Ok(serde_json::Value::Null)
}
