use anyhow::{Context, Result};
use scraper::{ElementRef, Html, Selector};
use serde::Serialize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

#[derive(Debug, Serialize, Default)]
pub struct ExtractResult {
    pub url: String,
    pub title: String,
    pub content: String,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub categories: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Collect inline text from a subtree, converting links/code/emphasis to markdown.
fn collect_inline(element: ElementRef<'_>) -> String {
    let mut parts: Vec<String> = Vec::new();
    for child in element.children() {
        match ElementRef::wrap(child) {
            Some(child_elem) => {
                let tag = child_elem.value().name();
                match tag {
                    "a" => {
                        let text = clean_text(&child_elem.text().collect::<String>());
                        let href = child_elem.value().attr("href").unwrap_or("");
                        if !text.is_empty() {
                            parts.push(format!("[{}]({})", text, href));
                        } else if !href.is_empty() {
                            parts.push(href.to_string());
                        }
                    }
                    "code" => {
                        let text = clean_text(&child_elem.text().collect::<String>());
                        parts.push(format!("`{}`", text));
                    }
                    "strong" | "b" => {
                        let text = clean_text(&child_elem.text().collect::<String>());
                        if !text.is_empty() {
                            parts.push(format!("**{}**", text));
                        }
                    }
                    "em" | "i" => {
                        let text = clean_text(&child_elem.text().collect::<String>());
                        if !text.is_empty() {
                            parts.push(format!("*{}*", text));
                        }
                    }
                    "br" => parts.push("  ".to_string()),
                    "img" => {
                        let alt = child_elem.value().attr("alt").unwrap_or("");
                        let src = child_elem.value().attr("src").unwrap_or("");
                        parts.push(format!("![{}]({})", alt, src));
                    }
                    _ => {
                        // Recurse for nested inline elements like <span>
                        let text = collect_inline(child_elem);
                        if !text.is_empty() {
                            parts.push(text);
                        }
                    }
                }
            }
            None => {
                // Text node
                let text = child.value().as_text().map(|t| t.text.to_string());
                if let Some(t) = text {
                    let cleaned = clean_text(&t);
                    if !cleaned.is_empty() {
                        parts.push(cleaned);
                    }
                }
            }
        }
    }
    parts.join(" ")
}

/// Formats block-level elements into markdown lines.
fn format_block(element: ElementRef<'_>, output: &mut Vec<String>) {
    let tag = element.value().name();

    match tag {
        "script" | "style" | "nav" | "footer" | "aside" => {}
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = tag[1..].parse::<usize>().unwrap_or(1);
            let text = collect_inline(element);
            if !text.is_empty() {
                output.push(format!("{} {}", "#".repeat(level), text));
                output.push(String::new());
            }
        }
        "p" => {
            let text = collect_inline(element);
            if !text.is_empty() {
                output.push(text);
                output.push(String::new());
            }
        }
        "blockquote" => {
            for line in element.text() {
                let trimmed = clean_text(line);
                if !trimmed.is_empty() {
                    output.push(format!("> {}", trimmed));
                }
            }
            output.push(String::new());
        }
        "pre" => {
            let code = element.text().collect::<String>();
            let code = code.trim();
            if !code.is_empty() {
                output.push("```".to_string());
                output.push(code.to_string());
                output.push("```".to_string());
                output.push(String::new());
            }
        }
        "ul" | "ol" => {
            let prefix = if tag == "ol" { "1." } else { "-" };
            for child in element.children() {
                if let Some(li) = ElementRef::wrap(child) {
                    if li.value().name() == "li" {
                        let text = collect_inline(li);
                        if !text.is_empty() {
                            output.push(format!("{} {}", prefix, text));
                        }
                    }
                }
            }
            output.push(String::new());
        }
        "hr" => {
            output.push("---".to_string());
            output.push(String::new());
        }
        "div" | "section" | "article" | "main" | "body" => {
            for child in element.children() {
                if let Some(child_elem) = ElementRef::wrap(child) {
                    format_block(child_elem, output);
                }
            }
        }
        _ => {
            // Treat unknown block-level as div — recurse into children
            for child in element.children() {
                if let Some(child_elem) = ElementRef::wrap(child) {
                    format_block(child_elem, output);
                }
            }
        }
    }
}

/// Convert HTML document to (title, markdown_content).
fn html_to_markdown(html: &str) -> (String, String) {
    let document = Html::parse_document(html);

    // Extract page title
    let title_sel = Selector::parse("title").unwrap();
    let page_title = document
        .select(&title_sel)
        .next()
        .map(|e| clean_text(&e.text().collect::<String>()))
        .unwrap_or_default();

    // Process body content
    let body_sel = Selector::parse("body").unwrap();
    let mut lines: Vec<String> = Vec::new();

    if let Some(body) = document.select(&body_sel).next() {
        format_block(body, &mut lines);
    }

    // Collapse consecutive blank lines
    let mut output = String::new();
    let mut prev_blank = false;
    for line in lines {
        if line.trim().is_empty() {
            if prev_blank {
                continue;
            }
            prev_blank = true;
            output.push('\n');
        } else {
            prev_blank = false;
            output.push_str(&line);
            output.push('\n');
        }
    }

    (page_title, output.trim().to_string())
}

/// Fetch a single URL with retry logic.
async fn fetch_url(
    client: &reqwest::Client,
    url: &str,
    timeout_secs: u64,
    max_retries: u32,
) -> Result<String> {
    let mut last_error = String::new();

    for attempt in 0..=max_retries {
        if attempt > 0 {
            let delay = Duration::from_secs(2u64.pow(attempt));
            tokio::time::sleep(delay).await;
        }

        match client
            .get(url)
            .timeout(Duration::from_secs(timeout_secs))
            .send()
            .await
        {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    return resp.text().await.context("Failed to read response body");
                } else {
                    last_error = format!("HTTP {}", status);
                    if status.as_u16() < 500 {
                        // Don't retry 4xx errors
                        break;
                    }
                }
            }
            Err(e) => {
                last_error = format!("{}", e);
            }
        }
    }

    Err(anyhow::anyhow!("Failed to fetch {}: {}", url, last_error))
}

/// Build a reqwest client, optionally bound to a proxy URL.
fn build_client(timeout_secs: u64, proxy: Option<&str>) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(timeout_secs + 5));
    if let Some(proxy) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    Ok(builder.build()?)
}

/// Pick a non-empty string field from a trafilatura JSON object.
fn opt_str(v: &serde_json::Value, key: &str) -> Option<String> {
    let s = v.get(key)?.as_str()?.trim();
    if s.is_empty() || s == "N/A" || s == "None" {
        None
    } else {
        Some(s.to_string())
    }
}

/// Pick a list field (or comma-separated string) from trafilatura JSON.
fn opt_list(v: &serde_json::Value, key: &str) -> Option<Vec<String>> {
    match v.get(key) {
        Some(serde_json::Value::Array(items)) => {
            let out: Vec<String> = items
                .iter()
                .filter_map(|i| i.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && *s != "N/A")
                .map(String::from)
                .collect();
            (!out.is_empty()).then_some(out)
        }
        Some(serde_json::Value::String(s)) => {
            let out: Vec<String> = s
                .split(',')
                .map(|p| p.trim())
                .filter(|p| !p.is_empty() && *p != "N/A")
                .map(String::from)
                .collect();
            (!out.is_empty()).then_some(out)
        }
        _ => None,
    }
}

/// Extract the main article text and metadata from HTML using the `trafilatura`
/// CLI (reads HTML on stdin, returns JSON with `text` and metadata fields).
async fn trafilatura_extract(html: &str) -> Result<serde_json::Value> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;

    let bin = std::env::var("WEB_TOOLS_TRAFILATURA_BIN")
        .unwrap_or_else(|_| "trafilatura".to_string());
    let mut child = tokio::process::Command::new(&bin)
        .args(["--json", "--no-comments", "--with-metadata"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to run {bin} (is trafilatura installed?)"))?;

    let mut stdin = child.stdin.take().context("trafilatura stdin unavailable")?;
    stdin.write_all(html.as_bytes()).await?;
    drop(stdin); // EOF

    let out = child.wait_with_output().await?;
    if !out.status.success() {
        anyhow::bail!("trafilatura exited with {}", out.status);
    }
    let value: serde_json::Value = serde_json::from_slice(&out.stdout)
        .context("trafilatura returned invalid JSON")?;
    Ok(value)
}

/// Extract content from multiple URLs in parallel.
///
/// When `proxies` is non-empty, one client per proxy is created and URLs are
/// assigned round-robin so a single proxy is not hammered. Concurrency is
/// limited by `parallel_max` (via semaphore). With `article` set, the main
/// article text is extracted via trafilatura (falls back to the built-in
/// markdown converter if trafilatura is unavailable or fails).
pub async fn extract(
    urls: Vec<String>,
    timeout_secs: u64,
    json: bool,
    max_retries: u32,
    parallel_max: usize,
    proxies: Vec<String>,
    article: bool,
) -> Result<()> {
    let clients: Vec<Arc<reqwest::Client>> = if proxies.is_empty() {
        vec![Arc::new(build_client(timeout_secs, None)?)]
    } else {
        proxies
            .iter()
            .map(|p| build_client(timeout_secs, Some(p)).map(Arc::new))
            .collect::<Result<Vec<_>>>()?
    };
    let parallel_max = if proxies.is_empty() {
        parallel_max.max(1)
    } else {
        parallel_max.min(clients.len()).max(1)
    };
    let semaphore = Arc::new(Semaphore::new(parallel_max));
    let counter = Arc::new(AtomicUsize::new(0));

    let mut handles = Vec::new();

    for url in &urls {
        let idx = counter.fetch_add(1, Ordering::SeqCst) % clients.len();
        let client = Arc::clone(&clients[idx]);
        let url = url.clone();
        let sem = Arc::clone(&semaphore);
        let timeout = timeout_secs;
        let retries = max_retries;
        let article_mode = article;

        handles.push(tokio::spawn(async move {
            // Acquire permit — limits concurrent in-flight requests
            let _permit = sem.acquire().await.expect("Semaphore closed");
            match fetch_url(&client, &url, timeout, retries).await {
                Ok(html) => {
                    let (builtin_title, content) = html_to_markdown(&html);
                    if !article_mode {
                        return ExtractResult {
                            url,
                            title: builtin_title,
                            content,
                            ..Default::default()
                        };
                    }
                    match trafilatura_extract(&html).await {
                        Ok(v) => {
                            let text = v
                                .get("text")
                                .and_then(|x| x.as_str())
                                .unwrap_or_default()
                                .to_string();
                            if text.trim().is_empty() {
                                return ExtractResult {
                                    url,
                                    title: builtin_title,
                                    content,
                                    ..Default::default()
                                };
                            }
                            ExtractResult {
                                title: opt_str(&v, "title").unwrap_or(builtin_title),
                                content: text,
                                author: opt_str(&v, "author"),
                                date: opt_str(&v, "date"),
                                description: opt_str(&v, "excerpt"),
                                site: opt_str(&v, "source-hostname")
                                    .or_else(|| opt_str(&v, "hostname")),
                                categories: opt_list(&v, "categories"),
                                tags: opt_list(&v, "tags"),
                                language: opt_str(&v, "language"),
                                url,
                                ..Default::default()
                            }
                        }
                        Err(_) => ExtractResult {
                            url,
                            title: builtin_title,
                            content,
                            ..Default::default()
                        },
                    }
                }
                Err(e) => ExtractResult {
                    url,
                    error: Some(format!("{:#}", e)),
                    ..Default::default()
                },
            }
        }));
    }

    let mut all_results: Vec<ExtractResult> = Vec::with_capacity(urls.len());
    for handle in handles {
        match handle.await {
            Ok(result) => all_results.push(result),
            Err(e) => {
                all_results.push(ExtractResult {
                    url: "unknown".to_string(),
                    error: Some(format!("Task panicked: {}", e)),
                    ..Default::default()
                });
            }
        }
    }

    // Output
    if json {
        println!("{}", serde_json::to_string_pretty(&all_results)?);
    } else {
        for result in &all_results {
            if !result.title.is_empty() {
                println!("## {}", result.title);
            }
            println!("URL: {}", result.url);
            println!();

            if let Some(ref err) = result.error {
                println!("Error: {}", err);
            } else {
                println!("{}", result.content);
            }

            println!();
            println!("---");
            println!();
        }
    }

    Ok(())
}
