//! You.com Search API backend for ai-search-mcp.
//!
//! When `search_engine` is set to `"youcom"`, the server calls
//! `POST https://ydc-index.io/v1/search` directly instead of routing
//! through an AI model's built-in search capability.

use crate::error::{AISearchError, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Default number of results to request from You.com Search API.
const DEFAULT_MAX_RESULTS: u32 = 10;

/// Default request timeout in seconds.
const DEFAULT_TIMEOUT_SECS: u64 = 30;

/// You.com Search API endpoint.
const YOUCOM_SEARCH_URL: &str = "https://ydc-index.io/v1/search";

#[derive(Debug, Clone)]
pub struct YoucomClient {
    http_client: Client,
    api_key: String,
    max_results: u32,
}

impl YoucomClient {
    /// Create a new YoucomClient.
    ///
    /// Returns an error if `api_key` is empty.
    pub fn new(api_key: String, max_results: u32) -> Result<Self> {
        if api_key.is_empty() {
            return Err(AISearchError::Config(
                "You.com API key cannot be empty".into(),
            ));
        }

        let http_client = Client::builder()
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .build()?;

        Ok(Self {
            http_client,
            api_key,
            max_results: if max_results > 0 { max_results } else { DEFAULT_MAX_RESULTS },
        })
    }

    /// Perform a web search and return formatted results as a string.
    pub async fn search(&self, query: &str) -> Result<String> {
        let payload = serde_json::json!({
            "query": query,
            "count": self.max_results,
        });

        let response = self
            .http_client
            .post(YOUCOM_SEARCH_URL)
            .header("X-API-Key", &self.api_key)
            .header("Content-Type", "application/json")
            .json(&payload)
            .send()
            .await?;

        let status = response.status();

        if status.as_u16() == 401 {
            return Err(AISearchError::Api {
                code: 401,
                message: "You.com API key is invalid or expired".into(),
            });
        }

        if status.as_u16() == 403 {
            return Err(AISearchError::Api {
                code: 403,
                message: "You.com API key lacks required permissions".into(),
            });
        }

        if !status.is_success() {
            return Err(AISearchError::Api {
                code: status.as_u16(),
                message: format!(
                    "You.com Search API request failed: HTTP {}",
                    status.as_u16()
                ),
            });
        }

        let response_data: YoucomResponse = response.json().await?;

        let web_results = response_data
            .results
            .web
            .unwrap_or_default();

        if web_results.is_empty() {
            return Ok("未找到相关搜索结果。".into());
        }

        let formatted = format_results(&web_results);
        Ok(formatted)
    }
}

/// Parse the You.com Search API response.
#[derive(Debug, Deserialize)]
struct YoucomResponse {
    results: YoucomResults,
}

#[derive(Debug, Deserialize)]
struct YoucomResults {
    #[serde(default)]
    web: Option<Vec<YoucomWebItem>>,
}

#[derive(Debug, Deserialize)]
struct YoucomWebItem {
    title: String,
    url: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    snippets: Option<Vec<String>>,
    #[serde(default)]
    page_age: Option<String>,
}

/// Format a list of You.com web search results into a readable string.
fn format_results(items: &[YoucomWebItem]) -> String {
    let mut output = String::new();

    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            output.push_str("\n\n");
        }

        output.push_str("标题: ");
        output.push_str(&item.title);
        output.push_str("\n链接: ");
        output.push_str(&item.url);

        // Prefer snippet over description; fall back to description.
        let snippet = item
            .snippets
            .as_ref()
            .and_then(|s| s.first())
            .map(|s| s.as_str())
            .or(item.description.as_deref())
            .unwrap_or_default();

        if !snippet.is_empty() {
            output.push_str("\n摘要: ");
            output.push_str(snippet);
        }

        if let Some(ref page_age) = item.page_age {
            if !page_age.is_empty() {
                output.push_str("\n时间: ");
                output.push_str(page_age);
            }
        }
    }

    output
}

// ─────────────────────────────────────────────────────────────────────────────
// Unit tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_format_results_single_item() {
        let items = vec![YoucomWebItem {
            title: "Example Page".into(),
            url: "https://example.com".into(),
            description: Some("This is a description.".into()),
            snippets: Some(vec!["Key snippet.".into()]),
            page_age: Some("2025-06-01".into()),
        }];

        let result = format_results(&items);

        assert!(result.contains("Example Page"));
        assert!(result.contains("https://example.com"));
        // snippets[0] takes precedence over description
        assert!(result.contains("Key snippet."));
        assert!(result.contains("2025-06-01"));
    }

    #[test]
    fn test_format_results_falls_back_to_description() {
        let items = vec![YoucomWebItem {
            title: "No Snippet Page".into(),
            url: "https://example.com/page".into(),
            description: Some("Fallback description.".into()),
            snippets: None,
            page_age: None,
        }];

        let result = format_results(&items);

        assert!(result.contains("Fallback description."));
    }

    #[test]
    fn test_format_results_empty_list() {
        let items: Vec<YoucomWebItem> = vec![];
        let result = format_results(&items);
        assert!(result.is_empty());
    }

    #[test]
    fn test_youcom_client_rejects_empty_api_key() {
        let result = YoucomClient::new(String::new(), 10);
        assert!(result.is_err());
    }

    #[test]
    fn test_youcom_response_deserialization() {
        let json = json!({
            "results": {
                "web": [
                    {
                        "title": "Test Title",
                        "url": "https://test.com",
                        "description": "Test description",
                        "snippets": ["Snippet 1"],
                        "page_age": "2025-01-01"
                    }
                ]
            }
        });

        let response: YoucomResponse = serde_json::from_value(json).unwrap();
        let web = response.results.web.unwrap();
        assert_eq!(web.len(), 1);
        assert_eq!(web[0].title, "Test Title");
        assert_eq!(web[0].url, "https://test.com");
    }

    #[test]
    fn test_youcom_response_missing_web_field() {
        let json = json!({
            "results": {}
        });

        let response: YoucomResponse = serde_json::from_value(json).unwrap();
        assert!(response.results.web.is_none());
    }
}
