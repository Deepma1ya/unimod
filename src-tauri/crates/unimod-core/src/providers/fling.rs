//! FLiNG Trainer adapter.
//!
//! Structure was derived from live documents on 2026-12-19 (see
//! `docs/REA_ARCHITECTURE.md` §2). Two details drive every design choice here:
//!
//! 1. The option separator is an **en dash** (U+2013), and one option's *hotkey* is
//!    itself a dash (`Num – – Damage Multiplier`). Splitting on the first dash
//!    corrupts the label; the hotkey prefix is therefore validated and the longest
//!    valid prefix wins.
//! 2. "Auto-Updating" vs "Standalone" is decided by the **filename** first, heading
//!    text second — headings are hand-edited, filenames are generated.

use crate::error::{CoreError, Result};
use crate::models::{
    BuildKind, IndexCard, OptionDef, OptionKind, ParsedDetail, TrainerDownload,
};
use crate::providers::TrainerProvider;
use crate::slugify;
use scraper::{ElementRef, Html, Selector};

pub const SOURCE_ID: &str = "fling";
pub const BASE: &str = "https://flingtrainer.com";

/// Site search URL (`/?s=<query>`). Verified live 2026-12-20: returns matching
/// trainer cards for e.g. `witcher 3` and `control`.
pub fn search_url(query: &str) -> String {
    format!(
        "{BASE}/?s={}",
        query.split_whitespace().collect::<Vec<_>>().join("+")
    )
}

pub struct FlingProvider;

fn sel(query: &str) -> Result<Selector> {
    Selector::parse(query).map_err(|e| CoreError::parse(format!("selector '{query}'"), e))
}

/// `34 Options · Game Version: v1.0x+ · Last Updated: 2026.12.16`
fn parse_meta(text: &str) -> (Option<u32>, Option<String>, Option<String>) {
    let normalised = text.replace('•', "·");
    let mut options = None;
    let mut version = None;
    let mut updated = None;
    for part in normalised.split('·') {
        let p = part.trim();
        if let Some(n) = p.strip_suffix("Options") {
            // The chunk may still carry the card's title text ahead of the count
            // ("Attack on Titan 3 Trainer 34 Options"), so take the last token.
            options = n
                .split_whitespace()
                .last()
                .and_then(|t| t.parse::<u32>().ok());
        } else if let Some(v) = p.strip_prefix("Game Version:") {
            // Trim any card text that follows the meta run in the same chunk.
            let v = v.split("Continue").next().unwrap_or(v).trim();
            if !v.is_empty() {
                version = Some(v.to_string());
            }
        } else if let Some(u) = p.strip_prefix("Last Updated:") {
            // The date is always a single token; anything after it is page chrome.
            if let Some(date) = u.split_whitespace().next() {
                updated = Some(date.to_string());
            }
        }
    }
    (options, version, updated)
}

/// A hotkey token as FLiNG writes it: `Num 1`, `Ctrl+Num 3`, `Alt+Num –`, `F5`.
fn is_hotkey(candidate: &str) -> bool {
    let mut rest = candidate.trim();
    if rest.is_empty() {
        return false;
    }
    loop {
        if let Some(r) = rest.strip_prefix("Ctrl+") {
            rest = r;
            continue;
        }
        if let Some(r) = rest.strip_prefix("Alt+") {
            rest = r;
            continue;
        }
        if let Some(r) = rest.strip_prefix("Shift+") {
            rest = r;
            continue;
        }
        break;
    }
    if rest == "Num" {
        // Bare "Num" is a modifier prefix, never a complete chord.
        return false;
    }
    if let Some(key) = rest.strip_prefix("Num ") {
        let key = key.trim();
        return key.chars().count() == 1
            && key
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | '–' | '—' | '/'));
    }
    if let Some(n) = rest.strip_prefix('F') {
        return !n.is_empty() && n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit());
    }
    false
}

/// Split `Num 1 – God Mode` into `("Num 1", "God Mode")`.
///
/// Scans every dash separator and keeps the one that yields the **longest valid
/// hotkey prefix**, which is what makes `Num – – Damage Multiplier` come out right.
fn split_option(line: &str) -> Option<(String, String)> {
    const SEPS: [&str; 3] = [" – ", " — ", " - "];
    let mut best: Option<(usize, String)> = None;
    for (idx, _) in line.char_indices() {
        let tail = &line[idx..];
        for sep in SEPS {
            if let Some(rest) = tail.strip_prefix(sep) {
                let prefix = line[..idx].trim();
                if is_hotkey(prefix) {
                    best = Some((idx, rest.trim().to_string()));
                }
            }
        }
    }
    best.map(|(idx, label)| (line[..idx].trim().to_string(), label))
}

fn group_for(hotkey: &str) -> String {
    if hotkey.starts_with("Ctrl+") {
        "Ctrl + Num".to_string()
    } else if hotkey.starts_with("Alt+") {
        "Alt + Num".to_string()
    } else if hotkey.starts_with("Shift+") {
        "Shift + Num".to_string()
    } else if hotkey.starts_with("Num") {
        "Num".to_string()
    } else {
        "Function keys".to_string()
    }
}

fn kind_for(label: &str) -> OptionKind {
    let lower = label.to_ascii_lowercase();
    if lower.contains("multiplier") {
        OptionKind::Slider
    } else if lower.starts_with("set ") || lower.starts_with("edit ") {
        OptionKind::Number
    } else {
        OptionKind::Toggle
    }
}

/// One option line → a typed option. Returns `None` for blank lines.
pub fn parse_option_line(line: &str, ordinal: u32, has_submenu: bool) -> Option<OptionDef> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    match split_option(trimmed) {
        Some((hotkey, label)) => Some(OptionDef {
            ordinal,
            group: group_for(&hotkey),
            kind: kind_for(&label),
            label,
            hotkey: Some(hotkey),
            has_submenu,
        }),
        None => Some(OptionDef {
            ordinal,
            group: "Other".to_string(),
            kind: kind_for(trimmed),
            label: trimmed.to_string(),
            hotkey: None,
            has_submenu,
        }),
    }
}

#[derive(Default)]
struct Segment {
    text: String,
    tooltip: bool,
}

/// Flatten a `<p>` element's inner HTML into `<br>`-delimited text segments
/// while remembering whether the page's tooltip icon (`tooltip-icon.png`)
/// appeared inside each segment. The icon is the source's marker for an
/// option that prompts for a value.
///
/// Working on `inner_html()` rather than the node tree keeps this module on
/// scraper's stable public surface (`ElementRef::inner_html`, no ego-tree types).
fn segments(el: ElementRef<'_>) -> Vec<Segment> {
    let html = el.inner_html();
    let mut out: Vec<Segment> = Vec::new();
    let mut text = String::new();
    let mut tooltip = false;
    let mut i = 0usize;

    while i < html.len() {
        let rest = &html[i..];
        if rest.starts_with('<') {
            let Some(gt) = rest.find('>') else { break };
            let tag: String = rest[..gt].to_ascii_lowercase();
            let name: String = tag[1..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '/')
                .collect();
            i += gt + 1;
            if name == "br" || name == "br/" {
                out.push(Segment {
                    text: decode_entities(&std::mem::take(&mut text)),
                    tooltip,
                });
                tooltip = false;
            } else if name == "img" && tag.contains("tooltip") {
                tooltip = true;
            }
            continue;
        }
        let ch = rest.chars().next().unwrap_or(' ');
        text.push(ch);
        i += ch.len_utf8();
    }
    out.push(Segment {
        text: decode_entities(&text),
        tooltip,
    });
    out
}

/// Decode the HTML entities a trainer label can carry. Unknown entities pass
/// through verbatim so a label is never damaged.
fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        let Some(semi) = after.find(';').filter(|&s| s <= 12) else {
            out.push_str(after);
            return out;
        };
        let entity = &after[1..semi];
        let decoded: Option<String> = match entity {
            "amp" => Some("&".into()),
            "lt" => Some("<".into()),
            "gt" => Some(">".into()),
            "quot" => Some("\"".into()),
            "apos" => Some("'".into()),
            "nbsp" => Some(" ".into()),
            "ndash" => Some("\u{2013}".into()),
            "mdash" => Some("\u{2014}".into()),
            e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16)
                .ok()
                .and_then(char::from_u32)
                .map(String::from),
            e if e.starts_with('#') => e[1..]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .map(String::from),
            _ => None,
        };
        match decoded {
            Some(d) => {
                out.push_str(&d);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Classify a download filename. Filename first, headings only as a tiebreak.
pub fn classify_filename(filename: &str) -> (BuildKind, Option<String>, Option<u32>) {
    let lower = filename.to_ascii_lowercase();
    let version = extract_version_token(filename);
    let claim = extract_option_claim(filename);
    if version.is_some() {
        (BuildKind::Standalone, version, claim)
    } else if lower.contains("autoupdate") || lower.contains("updated") {
        (BuildKind::AutoUpdating, None, claim)
    } else {
        // No version token at all: the source replaces this file in place.
        (BuildKind::AutoUpdating, None, claim)
    }
}

/// `Attack.on.Titan.3.v1.0x.Plus.34.Trainer-FLiNG` → `v1.0x`
fn extract_version_token(filename: &str) -> Option<String> {
    let chars: Vec<char> = filename.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == 'v' || chars[i] == 'V' {
            let start = i;
            let mut j = i + 1;
            if j < chars.len() && chars[j].is_ascii_digit() {
                while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                    j += 1;
                }
                // optional trailing wildcard: "0x"
                if j < chars.len() && (chars[j] == 'x' || chars[j] == 'X') {
                    j += 1;
                }
                // optional "-v1.2.3" upper bound
                if j + 1 < chars.len() && chars[j] == '-' && (chars[j + 1] == 'v' || chars[j + 1] == 'V') {
                    let mut k = j + 2;
                    if k < chars.len() && chars[k].is_ascii_digit() {
                        while k < chars.len() && (chars[k].is_ascii_digit() || chars[k] == '.') {
                            k += 1;
                        }
                        j = k;
                    }
                }
                let token: String = chars[start..j].iter().collect();
                // The digit/dot run can swallow the dot before "Plus" — trim it.
                let token = token.trim_end_matches('.').to_string();
                if token.chars().filter(|c| c.is_ascii_digit()).count() > 0 {
                    return Some(token);
                }
            }
        }
        i += 1;
    }
    None
}

/// `…Plus.34.Trainer-FLiNG` → `Some(34)`
fn extract_option_claim(filename: &str) -> Option<u32> {
    let lower = filename.to_ascii_lowercase();
    let idx = lower.find("plus.")?;
    let rest = &lower[idx + 5..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn resolve(url: &str, base: &str) -> String {
    if url.starts_with("http") {
        url.to_string()
    } else if url.starts_with('/') {
        format!("{base}{url}")
    } else {
        format!("{base}/{url}")
    }
}

impl TrainerProvider for FlingProvider {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }

    fn display_name(&self) -> &'static str {
        "FLiNG Trainer"
    }

    fn base_url(&self) -> &'static str {
        BASE
    }

    fn index_url(&self, page: u32) -> String {
        if page <= 1 {
            format!("{BASE}/trainer/")
        } else {
            // FLiNG's real pager is /category/trainer/page/N/ — the
            // /trainer/page/N/ link printed in the HTML is a dead redirect
            // that returns 404, which aborted syncs at page 2.
            format!("{BASE}/category/trainer/page/{page}/")
        }
    }

    fn parse_index(&self, body: &str) -> Result<Vec<IndexCard>> {
        let doc = Html::parse_document(body);
        let article_sel = sel("article")?;
        let heading_sel = sel("h2 a, h3 a, h1 a")?;
        let link_sel = sel("a[href*=\"-trainer/\"]")?;
        let img_sel = sel("img[src*=\"/wp-content/uploads/\"]")?;

        let mut cards = Vec::new();
        for article in doc.select(&article_sel) {
            let anchor = article
                .select(&heading_sel)
                .find(|a| a.value().attr("href").is_some())
                .or_else(|| article.select(&link_sel).next());
            let Some(anchor) = anchor else { continue };
            let Some(href) = anchor.value().attr("href") else {
                continue;
            };
            if !href.contains("-trainer") {
                continue;
            }
            let title = anchor.text().collect::<String>().trim().to_string();
            if title.is_empty() {
                continue;
            }
            let url = resolve(href, BASE);
            let slug = url
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .map(slugify)
                .unwrap_or_else(|| slugify(&title));
            let thumb_url = article
                .select(&img_sel)
                .next()
                .and_then(|i| i.value().attr("src"))
                .map(|s| s.to_string());
            let text: String = article.text().collect::<Vec<_>>().join(" ");
            let (option_count, game_version, updated) = parse_meta(&text);

            cards.push(IndexCard {
                title,
                slug,
                url,
                thumb_url,
                option_count,
                game_version,
                updated,
            });
        }

        if cards.is_empty() {
            return Err(CoreError::parse(
                "fling::index",
                "no trainer cards matched — DOM may have changed",
            ));
        }
        Ok(cards)
    }

    fn parse_detail(&self, body: &str, url: &str) -> Result<ParsedDetail> {
        let doc = Html::parse_document(body);

        let title = ["h1", "h2", ".entry-title"]
            .iter()
            .filter_map(|s| sel(s).ok())
            .find_map(|s| {
                doc.select(&s)
                    .next()
                    .map(|e| e.text().collect::<String>().trim().to_string())
                    .filter(|t| !t.is_empty())
            })
            .unwrap_or_else(|| {
                url.trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("Unknown trainer")
                    .to_string()
            });

        let cover_url = sel("meta[property=\"og:image\"]")
            .ok()
            .and_then(|s| doc.select(&s).next().and_then(|m| m.value().attr("content")))
            .map(|s| s.to_string());

        let page_text: String = doc.root_element().text().collect::<Vec<_>>().join(" ");
        let (option_count, game_version, updated) = parse_meta(&page_text);

        // --- options -------------------------------------------------------
        let heading_sel = sel("h3, h4, h5, h6")?;
        let mut options: Vec<OptionDef> = Vec::new();
        let mut ordinal = 0u32;

        if let Some(heading) = doc
            .select(&heading_sel)
            .find(|h| h.text().collect::<String>().trim().eq_ignore_ascii_case("options"))
        {
            for sibling in heading.next_siblings() {
                let Some(el) = ElementRef::wrap(sibling) else {
                    continue;
                };
                match el.value().name() {
                    "p" => {
                        for seg in segments(el) {
                            ordinal += 1;
                            if let Some(opt) = parse_option_line(&seg.text, ordinal, seg.tooltip) {
                                options.push(opt);
                            }
                        }
                    }
                    // The options block is a run of <p>; anything block-level after
                    // it is the download section or the footer.
                    "table" | "div" | "h3" | "h4" => break,
                    _ => {}
                }
            }
        }

        // --- downloads -----------------------------------------------------
        let table_sel = sel("table")?;
        let th_sel = sel("th")?;
        let row_sel = sel("tr")?;
        let cell_sel = sel("td")?;
        let dl_sel = sel("a[href*=\"/downloads/\"]")?;

        let mut downloads = Vec::new();
        for table in doc.select(&table_sel) {
            let header: String = table
                .select(&th_sel)
                .map(|t| t.text().collect::<String>())
                .collect::<Vec<_>>()
                .join(" ");
            let looks_like_downloads =
                header.contains("File") && header.contains("Date") || header.contains("Downloads");
            if !looks_like_downloads {
                continue;
            }
            for row in table.select(&row_sel) {
                let Some(anchor) = row.select(&dl_sel).next() else {
                    continue;
                };
                let Some(href) = anchor.value().attr("href") else {
                    continue;
                };
                let filename = anchor
                    .value()
                    .attr("title")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| anchor.text().collect::<String>().trim().to_string());
                if filename.is_empty() {
                    continue;
                }
                let cells: Vec<String> = row
                    .select(&cell_sel)
                    .map(|c| c.text().collect::<String>().trim().to_string())
                    .collect();
                let (kind, version_range, option_claim) = classify_filename(&filename);
                downloads.push(TrainerDownload {
                    url: resolve(href, BASE),
                    filename,
                    date: cells.get(1).cloned().filter(|s| !s.is_empty()),
                    size: cells.get(2).cloned().filter(|s| !s.is_empty()),
                    kind,
                    version_range,
                    option_claim,
                });
            }
        }

        // --- notes ---------------------------------------------------------
        let mut notes = Vec::new();
        for p in doc.select(&sel("p")?) {
            let text = p.text().collect::<String>();
            let lower = text.to_ascii_lowercase();
            if lower.contains("note:") || lower.contains("anti-cheat") || lower.contains("anticheat") {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    notes.push(trimmed.to_string());
                }
            }
        }

        if options.is_empty() && downloads.is_empty() {
            return Err(CoreError::parse(
                "fling::detail",
                "neither an options list nor a download table was found",
            ));
        }

        Ok(ParsedDetail {
            title,
            cover_url,
            game_version,
            updated,
            option_count: option_count.or(if options.is_empty() {
                None
            } else {
                Some(options.len() as u32)
            }),
            options,
            downloads,
            notes: notes.join("\n"),
        })
    }

    fn exposes_options(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = include_str!("fixtures/fling_index.html");
    const DETAIL: &str = include_str!("fixtures/fling_detail.html");

    #[test]
    fn parses_index_cards_with_meta() {
        let cards = FlingProvider.parse_index(INDEX).expect("index parses");
        assert_eq!(cards.len(), 2);

        let first = &cards[0];
        assert_eq!(first.title, "Attack on Titan 3 Trainer");
        assert_eq!(first.slug, "attack-on-titan-3-trainer");
        assert_eq!(first.option_count, Some(34));
        assert_eq!(first.game_version.as_deref(), Some("v1.0x+"));
        assert_eq!(first.updated.as_deref(), Some("2026.12.16"));
        assert!(first.thumb_url.as_deref().unwrap_or("").contains("header-4"));
        assert!(first.url.ends_with("/trainer/attack-on-titan-3-trainer/"));

        let second = &cards[1];
        assert_eq!(second.game_version.as_deref(), Some("v1.0-v20261014+"));
    }

    #[test]
    fn parses_options_including_dash_hotkeys() {
        let detail = FlingProvider.parse_detail(DETAIL, "https://flingtrainer.com/trainer/x/").expect("detail parses");
        assert_eq!(detail.title, "Attack on Titan 3 Trainer");
        assert_eq!(detail.options.len(), 9, "every option line yields exactly one option");

        let god = &detail.options[0];
        assert_eq!(god.hotkey.as_deref(), Some("Num 1"));
        assert_eq!(god.label, "God Mode/Ignore Hits");
        assert!(god.has_submenu, "tooltip icon marks a value prompt");
        assert_eq!(god.group, "Num");

        // The acid test: hotkey is itself a dash.
        let dmg = detail
            .options
            .iter()
            .find(|o| o.label == "Damage Multiplier")
            .expect("damage multiplier present");
        assert_eq!(dmg.hotkey.as_deref(), Some("Num –"));
        assert_eq!(dmg.kind, OptionKind::Slider);

        let edit = detail
            .options
            .iter()
            .find(|o| o.label == "Edit Money")
            .expect("edit money present");
        assert_eq!(edit.hotkey.as_deref(), Some("Ctrl+Num 1"));
        assert_eq!(edit.group, "Ctrl + Num");
        assert_eq!(edit.kind, OptionKind::Number);

        let speed = detail
            .options
            .iter()
            .find(|o| o.label == "Set Game Speed")
            .expect("set game speed present");
        assert_eq!(speed.hotkey.as_deref(), Some("Alt+Num –"));
        assert_eq!(speed.group, "Alt + Num");
    }

    #[test]
    fn parses_download_table_and_classifies_the_build() {
        let detail = FlingProvider.parse_detail(DETAIL, "https://flingtrainer.com/trainer/x/").unwrap();
        assert_eq!(detail.downloads.len(), 2);

        let standalone = &detail.downloads[0];
        assert_eq!(standalone.kind, BuildKind::Standalone);
        assert_eq!(standalone.version_range.as_deref(), Some("v1.0x"));
        assert_eq!(standalone.option_claim, Some(34));
        assert_eq!(standalone.size.as_deref(), Some("944 KB"));
        assert_eq!(standalone.date.as_deref(), Some("2026-12-16 18:11"));
        assert!(standalone.url.starts_with("https://flingtrainer.com/downloads/"));

        let auto = &detail.downloads[1];
        assert_eq!(auto.kind, BuildKind::AutoUpdating, "no version token → auto-updating");
    }

    #[test]
    fn option_count_from_meta_wins_over_parsed_count() {
        let detail = FlingProvider.parse_detail(DETAIL, "https://flingtrainer.com/trainer/x/").unwrap();
        assert_eq!(detail.option_count, Some(34));
    }

    #[test]
    fn rejects_a_page_with_neither_options_nor_downloads() {
        let err = FlingProvider.parse_detail("<html><body><h1>x</h1></body></html>", "u");
        assert!(err.is_err());
    }

    #[test]
    fn version_token_extraction_is_bounded() {
        assert_eq!(extract_version_token("Game.v1.2.3.Plus.9.Trainer-FLiNG").as_deref(), Some("v1.2.3"));
        assert_eq!(extract_version_token("Game.v1.0-v1.3.0.Plus.40.Trainer-FLiNG").as_deref(), Some("v1.0-v1.3.0"));
        assert_eq!(extract_version_token("Game.v1.0x.Plus.34.Trainer-FLiNG").as_deref(), Some("v1.0x"));
        assert_eq!(extract_version_token("Game.Trainer-FLiNG"), None);
        assert_eq!(extract_option_claim("Game.v1.Plus.52.Trainer-FLiNG"), Some(52));
    }

    #[test]
    fn hotkey_validation_rejects_labels() {
        assert!(is_hotkey("Num 1"));
        assert!(is_hotkey("Ctrl+Num 1"));
        assert!(is_hotkey("Alt+Num –"));
        assert!(is_hotkey("F12"));
        assert!(!is_hotkey("Num"));
        assert!(!is_hotkey("God Mode"));
        assert!(!is_hotkey("Num 12"));
    }
}
