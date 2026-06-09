use anyhow::{Context, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use scraper::{Html, Selector};
use serde::Serialize;
use std::time::Duration;

#[derive(Debug, Serialize)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_hlword(text: &str) -> String {
    text.replace("<hlword>", "")
        .replace("</hlword>", "")
        .replace("<b>", "")
        .replace("</b>", "")
}

fn urlencode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            ' ' => "+".to_string(),
            _ => format!("%{:02X}", c as u8),
        })
        .collect()
}

// ========================================================================
// XMLStock Yandex backend
// ========================================================================

async fn search_xmlstock_yandex(
    client: &reqwest::Client,
    query: &str,
    count: usize,
    user: &str,
    key: &str,
    page: u32,
    lr: Option<&str>,
    sortby: Option<&str>,
    domain: Option<&str>,
) -> Result<Vec<SearchResult>> {
    let mut url = format!(
        "https://xmlstock.com/yandex/xml/?user={}&key={}",
        user.trim(),
        key.trim()
    );
    if let Some(lr_val) = lr {
        url.push_str(&format!("&lr={}", lr_val));
    }
    if let Some(d) = domain {
        url.push_str(&format!("&domain={}", d));
    }

    let mut body = String::from(r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    body.push_str("<request>");
    body.push_str(&format!("<query>{}</query>", xml_escape(query)));
    if let Some(s) = sortby {
        body.push_str(&format!(r#"<sortby order="descending">{}</sortby>"#, s));
    }
    body.push_str(&format!("<page>{}</page>", page));
    body.push_str("<maxpassages>3</maxpassages>");
    body.push_str(&format!(
        r#"<groupings><groupby attr="d" mode="deep" groups-on-page="{}" docs-in-group="1" /></groupings>"#,
        count.min(100)
    ));
    body.push_str("</request>");

    let resp = client
        .post(&url)
        .header("Content-Type", "application/xml")
        .body(body)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .context("XMLStock request failed")?;

    let status = resp.status();
    let xml_text = resp.text().await?;

    if !status.is_success() {
        anyhow::bail!("XMLStock returned HTTP {}: {}", status, xml_text.chars().take(200).collect::<String>());
    }

    // Проверка на ошибку в XML-ответе
    if xml_text.contains("<error") {
        if let Some(err_msg) = extract_error(&xml_text) {
            anyhow::bail!("XMLStock error: {}", err_msg);
        }
    }

    parse_yandex_xml(&xml_text)
}

fn xml_escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&apos;".to_string(),
            _ => c.to_string(),
        })
        .collect()
}

fn extract_error(xml: &str) -> Option<String> {
    // Quick-extract <error code="N">message</error>
    let start = xml.find("<error")?;
    let msg_start = xml[start..].find('>')? + start + 1;
    let msg_end = xml[msg_start..].find("</error>")?;
    Some(xml[msg_start..msg_start + msg_end].trim().to_string())
}

fn parse_yandex_xml(xml: &str) -> Result<Vec<SearchResult>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);

    let mut results: Vec<SearchResult> = Vec::new();
    let mut in_doc = false;
    let mut in_url = false;
    let mut in_title = false;
    let mut in_passage = false;

    let mut current_url = String::new();
    let mut current_title = String::new();
    let mut current_snippet = String::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"doc" => {
                    in_doc = true;
                    current_url.clear();
                    current_title.clear();
                    current_snippet.clear();
                }
                b"url" if in_doc => in_url = true,
                b"title" if in_doc => in_title = true,
                b"passage" if in_doc => in_passage = true,
                _ => {}
            },
            Ok(Event::Text(ref e)) => {
                let text = e.unescape().unwrap_or_default().to_string();
                if in_url {
                    current_url.push_str(&text);
                } else if in_title {
                    current_title.push_str(&text);
                } else if in_passage && current_snippet.is_empty() {
                    current_snippet = text;
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                b"doc" => {
                    if in_doc && !current_url.is_empty() {
                        results.push(SearchResult {
                            title: clean_text(&strip_hlword(&current_title)),
                            url: current_url.clone(),
                            snippet: clean_text(&strip_hlword(&current_snippet)),
                        });
                    }
                    in_doc = false;
                }
                b"url" => in_url = false,
                b"title" => in_title = false,
                b"passage" => in_passage = false,
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => anyhow::bail!("XML parse error: {}", e),
            _ => {}
        }
        buf.clear();
    }

    Ok(results)
}

// ========================================================================
// XMLStock Google backend (GET)
// ========================================================================

async fn search_xmlstock_google(
    client: &reqwest::Client,
    query: &str,
    count: usize,
    user: &str,
    key: &str,
    page: u32,
    lr: Option<&str>,
    domain: Option<&str>,
) -> Result<Vec<SearchResult>> {
    let mut url = format!(
        "https://xmlstock.com/google/xml/?user={}&key={}&query={}",
        user.trim(),
        key.trim(),
        urlencode(query),
    );

    if let Some(lr_val) = lr {
        url.push_str(&format!("&lr={}", lr_val));
    }
    if let Some(d) = domain {
        url.push_str(&format!("&domain={}", d));
    }

    // Google XML возвращает макс 10 результатов на страницу.
    // Для count > 10 — запрашиваем несколько страниц.
    if count <= 10 {
        url.push_str(&format!("&page={}", page));
        let resp = client.get(&url).timeout(Duration::from_secs(60)).send().await?;
        let status = resp.status();
        let xml_text = resp.text().await?;
        if !status.is_success() {
            anyhow::bail!("Google XML returned HTTP {}: {}", status, xml_text.chars().take(200).collect::<String>());
        }
        if xml_text.contains("<error") {
            if let Some(err_msg) = extract_error(&xml_text) {
                anyhow::bail!("Google XML error: {}", err_msg);
            }
        }
        parse_yandex_xml(&xml_text)
    } else {
        // count > 10 — пагинация
        let pages_needed = (count + 9) / 10; // округление вверх
        let mut all_results = Vec::new();
        for p in page..page + pages_needed as u32 {
            if all_results.len() >= count {
                break;
            }
            let mut page_url = url.clone();
            page_url.push_str(&format!("&page={}", p));
            match client.get(&page_url).timeout(Duration::from_secs(60)).send().await {
                Ok(resp) => {
                    if let Ok(xml_text) = resp.text().await {
                        if let Ok(mut results) = parse_yandex_xml(&xml_text) {
                            all_results.append(&mut results);
                        }
                    }
                }
                Err(_) => break,
            }
        }
        all_results.truncate(count);
        Ok(all_results)
    }
}

// ========================================================================
// DuckDuckGo fallback backend
// ========================================================================

async fn search_duckduckgo(
    client: &reqwest::Client,
    query: &str,
    count: usize,
) -> Result<Vec<SearchResult>> {
    let url = format!(
        "https://html.duckduckgo.com/html/?q={}",
        urlencode(query)
    );
    let resp = client.get(&url).timeout(Duration::from_secs(15)).send().await?;
    let html = resp.text().await?;
    let document = Html::parse_document(&html);

    let result_sel = Selector::parse(".result").unwrap();
    let title_sel = Selector::parse(".result__a").unwrap();
    let snippet_sel = Selector::parse(".result__snippet").unwrap();
    let url_frag_sel = Selector::parse(".result__url").unwrap();

    let mut results: Vec<SearchResult> = Vec::new();

    for elem in document.select(&result_sel) {
        if results.len() >= count {
            break;
        }

        let title = elem
            .select(&title_sel)
            .next()
            .map(|e| e.text().collect::<String>())
            .unwrap_or_default();

        let snippet = elem
            .select(&snippet_sel)
            .next()
            .map(|e| e.text().collect::<String>())
            .unwrap_or_default();

        let href: String = elem
            .select(&url_frag_sel)
            .next()
            .and_then(|e| e.attr("href"))
            .unwrap_or("")
            .to_string();

        let title = clean_text(&title);
        let snippet = clean_text(&snippet);

        if !title.is_empty() {
            results.push(SearchResult {
                title,
                url: href,
                snippet,
            });
        }
    }

    Ok(results)
}

// ========================================================================
// Public API
// ========================================================================

#[derive(Default)]
pub struct SearchOptions<'a> {
    pub query: &'a str,
    pub count: usize,
    pub json: bool,
    pub source: &'a str,           // "yandex" | "google" | "duckduckgo"
    pub user: Option<&'a str>,     // XMLStock user ID
    pub key: Option<&'a str>,      // XMLStock API key
    pub page: u32,                 // page number (0-based)
    pub lr: Option<&'a str>,       // region ID
    pub sortby: Option<&'a str>,  // "rlv" | "tm"
    pub domain: Option<&'a str>,   // "ru", "com", etc.
    pub no_region: bool,           // global search (no region)
}

pub async fn search(opts: &SearchOptions<'_>) -> Result<()> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(30))
        .build()?;

    let has_creds = opts.user.is_some_and(|u| !u.is_empty())
        && opts.key.is_some_and(|k| !k.is_empty());

    let results = match opts.source {
        "yandex" => {
            if has_creds {
                let lr = if opts.no_region { None } else { opts.lr };
                search_xmlstock_yandex(
                    &client, opts.query, opts.count,
                    opts.user.unwrap(), opts.key.unwrap(),
                    opts.page, lr, opts.sortby, opts.domain,
                ).await
            } else {
                eprintln!("[web-tools] No XMLStock credentials, falling back to DuckDuckGo");
                search_duckduckgo(&client, opts.query, opts.count).await
            }
        }
        "google" => {
            if has_creds {
                search_xmlstock_google(
                    &client, opts.query, opts.count,
                    opts.user.unwrap(), opts.key.unwrap(),
                    opts.page, opts.lr, opts.domain,
                ).await
            } else {
                eprintln!("[web-tools] No XMLStock credentials, falling back to DuckDuckGo");
                search_duckduckgo(&client, opts.query, opts.count).await
            }
        }
        "duckduckgo" | _ => {
            search_duckduckgo(&client, opts.query, opts.count).await
        }
    }?;

    if opts.json {
        println!("{}", serde_json::to_string_pretty(&results)?);
    } else {
        for (i, r) in results.iter().enumerate() {
            println!("{}. [{}]({})", i + 1, r.title, r.url);
            if !r.snippet.is_empty() {
                println!("   {}", r.snippet);
            }
            println!();
        }
    }

    Ok(())
}
