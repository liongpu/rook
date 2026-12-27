//! Structured metadata extractor (JSON-LD, OpenGraph, Twitter Cards,
//! canonical/RSS/Atom discovery links, meta refresh, and modal/overlay signal).
use super::{Document, Kind, Namespace, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_JSON_LD_BLOCKS: usize = 16;
const MAX_JSON_LD_TOTAL_BYTES: usize = 64 * 1024;
const MAX_FEEDS: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedLink {
    pub kind: String,
    pub href: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageMetadata {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub robots: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_refresh: Option<String>,
    pub open_graph: BTreeMap<String, String>,
    pub twitter: BTreeMap<String, String>,
    pub json_ld: Vec<serde_json::Value>,
    pub feeds: Vec<FeedLink>,
    pub modal_overlay_suspected: bool,
}

impl Document {
    pub fn extract_metadata(&self) -> Result<PageMetadata> {
        let mut title = self.title();
        title.truncate(title.floor_char_boundary(4096));
        let mut lang = None;
        let mut description = None;
        let mut canonical = None;
        let mut robots = None;
        let mut meta_refresh = None;
        let mut open_graph = BTreeMap::new();
        let mut twitter = BTreeMap::new();
        let mut json_ld = Vec::new();
        let mut json_ld_bytes = 0usize;
        let mut feeds = Vec::new();
        let mut modal_overlay_suspected = false;

        for id in self.descendant_ids(0) {
            let node = &self.nodes[id];
            if node.namespace != Namespace::Html {
                continue;
            }
            let Kind::Element(tag) = &node.kind else {
                continue;
            };
            match tag.as_str() {
                "html" => {
                    if lang.is_none()
                        && let Some(l) = node.attributes.get("lang").map(|s| s.trim())
                        && !l.is_empty()
                    {
                        lang = Some(l.chars().take(64).collect());
                    }
                }
                "meta" => {
                    let content = node
                        .attributes
                        .get("content")
                        .map(|s| s.trim().chars().take(1024).collect::<String>());
                    if let Some(http_equiv) = node.attributes.get("http-equiv")
                        && http_equiv.eq_ignore_ascii_case("refresh")
                        && meta_refresh.is_none()
                    {
                        meta_refresh = content.clone();
                    }
                    if let Some(name) = node.attributes.get("name").map(|s| s.trim())
                        && let Some(val) = &content
                        && !val.is_empty()
                    {
                        let lower = name.to_ascii_lowercase();
                        if lower == "description" && description.is_none() {
                            description = Some(val.clone());
                        } else if lower == "robots" && robots.is_none() {
                            robots = Some(val.clone());
                        } else if lower.starts_with("twitter:") && twitter.len() < 32 {
                            twitter.entry(lower).or_insert_with(|| val.clone());
                        }
                    }
                    if let Some(prop) = node.attributes.get("property").map(|s| s.trim())
                        && let Some(val) = &content
                        && !val.is_empty()
                    {
                        let lower = prop.to_ascii_lowercase();
                        if lower.starts_with("og:") && open_graph.len() < 32 {
                            open_graph.entry(lower).or_insert_with(|| val.clone());
                        }
                    }
                }
                "link" => {
                    let rel = node
                        .attributes
                        .get("rel")
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    let href = node
                        .attributes
                        .get("href")
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty());
                    if let Some(href) = href {
                        let rels: Vec<&str> = rel.split_whitespace().collect();
                        if rels.contains(&"canonical") && canonical.is_none() {
                            canonical = Some(href.chars().take(2048).collect());
                        }
                        if rels.contains(&"alternate")
                            && feeds.len() < MAX_FEEDS
                            && let Some(ty) = node.attributes.get("type").map(|s| s.trim())
                        {
                            let ty_lower = ty.to_ascii_lowercase();
                            if matches!(
                                ty_lower.as_str(),
                                "application/rss+xml"
                                    | "application/atom+xml"
                                    | "application/feed+json"
                            ) {
                                feeds.push(FeedLink {
                                    kind: ty_lower,
                                    href: href.chars().take(2048).collect(),
                                    title: node
                                        .attributes
                                        .get("title")
                                        .map(|s| s.trim().chars().take(256).collect()),
                                });
                            }
                        }
                    }
                }
                "script" => {
                    if json_ld.len() < MAX_JSON_LD_BLOCKS
                        && node
                            .attributes
                            .get("type")
                            .is_some_and(|t| t.trim().eq_ignore_ascii_case("application/ld+json"))
                    {
                        let raw = self.text_content(id)?;
                        if raw.len() <= MAX_JSON_LD_TOTAL_BYTES
                            && json_ld_bytes.saturating_add(raw.len()) <= MAX_JSON_LD_TOTAL_BYTES
                            && let Ok(parsed) =
                                serde_json::from_str::<serde_json::Value>(raw.trim())
                        {
                            json_ld_bytes += raw.len();
                            json_ld.push(parsed);
                        }
                    }
                }
                "dialog" => {
                    if node.attributes.contains_key("open")
                        && !node.attributes.contains_key("hidden")
                    {
                        modal_overlay_suspected = true;
                    }
                }
                _ => {
                    if !modal_overlay_suspected && !node.attributes.contains_key("hidden") {
                        let is_modal = node
                            .attributes
                            .get("aria-modal")
                            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                            || node.attributes.get("role").is_some_and(|v| {
                                v.eq_ignore_ascii_case("dialog")
                                    || v.eq_ignore_ascii_case("alertdialog")
                            });
                        if is_modal {
                            modal_overlay_suspected = true;
                        }
                    }
                }
            }
        }

        Ok(PageMetadata {
            title,
            lang,
            description,
            canonical,
            robots,
            meta_refresh,
            open_graph,
            twitter,
            json_ld,
            feeds,
            modal_overlay_suspected,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_json_ld_opengraph_feeds_and_modal_signal() {
        let doc = Document::parse(
            "<html lang=\"vi\"><head>\
            <title>Rook Docs</title>\
            <meta name=\"description\" content=\"Fast sandboxed browser\">\
            <meta property=\"og:title\" content=\"Rook Browser\">\
            <meta name=\"twitter:card\" content=\"summary_large_image\">\
            <link rel=\"canonical\" href=\"https://rook.example/docs\">\
            <link rel=\"alternate\" type=\"application/rss+xml\" title=\"News\" href=\"/feed.xml\">\
            <script type=\"application/ld+json\">{\"@type\":\"SoftwareApplication\",\"name\":\"Rook\"}</script>\
            </head><body><div role=\"dialog\" aria-modal=\"true\">Accept cookies</div></body></html>",
        )
        .unwrap();
        let meta = doc.extract_metadata().unwrap();
        assert_eq!(meta.title, "Rook Docs");
        assert_eq!(meta.lang.as_deref(), Some("vi"));
        assert_eq!(meta.description.as_deref(), Some("Fast sandboxed browser"));
        assert_eq!(meta.canonical.as_deref(), Some("https://rook.example/docs"));
        assert_eq!(
            meta.open_graph.get("og:title").map(String::as_str),
            Some("Rook Browser")
        );
        assert_eq!(meta.feeds.len(), 1);
        assert_eq!(meta.feeds[0].href, "/feed.xml");
        assert_eq!(meta.json_ld.len(), 1);
        assert_eq!(meta.json_ld[0]["name"], "Rook");
        assert!(meta.modal_overlay_suspected);
    }
}
