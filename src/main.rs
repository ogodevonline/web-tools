use clap::{Parser, Subcommand};
use anyhow::{Context, Result};

mod search;
mod extract;

#[derive(Parser)]
#[command(name = "web-tools", about = "Search (Yandex XML / Google XML / DuckDuckGo) and extract web content")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Search the web (Yandex XMLSearch via XMLStock, or DuckDuckGo fallback)
    Search {
        /// Search query
        query: String,

        /// Number of results (max 100 for XMLStock)
        #[arg(short, long, default_value = "5")]
        count: usize,

        /// JSON output
        #[arg(short, long)]
        json: bool,

        /// Search source: "yandex" (XMLStock, РФ), "google" (XMLStock, мир), "duckduckgo" (fallback)
        #[arg(short = 's', long, default_value = "yandex")]
        source: String,

        /// XMLStock user ID (env: XMLSTOCK_USER)
        #[arg(long)]
        user: Option<String>,

        /// XMLStock API key (env: XMLSTOCK_KEY)
        #[arg(long)]
        key: Option<String>,

        /// Page number (0-based)
        #[arg(short = 'p', long, default_value = "0")]
        page: u32,

        /// Region ID (Yandex: 213=Москва, 2=СПб, etc.)
        #[arg(long)]
        lr: Option<String>,

        /// Sort by: "rlv" (relevance) or "tm" (time)
        #[arg(long)]
        sortby: Option<String>,

        /// Domain zone: "ru", "com", "by", "kz", etc.
        #[arg(long)]
        domain: Option<String>,

        /// Global search (no region)
        #[arg(long)]
        no_region: bool,
    },
    /// Extract content from URLs
    Extract {
        /// URLs to extract
        urls: Vec<String>,

        /// Timeout per URL in seconds
        #[arg(short, long, default_value = "15")]
        timeout: u64,

        /// JSON output
        #[arg(short, long)]
        json: bool,

        /// Max retries
        #[arg(short = 'r', long, default_value = "2")]
        retry: u32,

        /// Parallel requests count (all URLs run concurrently, this limits max in-flight)
        #[arg(short, long, default_value = "10")]
        parallel: usize,

        /// Proxy URL, repeatable, e.g. http://user:pass@host:port
        #[arg(short = 'x', long = "proxy")]
        proxy: Vec<String>,

        /// File with one proxy URL per line (can be combined with --proxy)
        #[arg(long)]
        proxy_file: Option<String>,

        /// Extract only the main article text (via trafilatura, if installed)
        #[arg(long)]
        article: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Search {
            query,
            count,
            json,
            source,
            user,
            key,
            page,
            lr,
            sortby,
            domain,
            no_region,
        } => {
            let user = user.or_else(|| std::env::var("XMLSTOCK_USER").ok());
            let key = key.or_else(|| std::env::var("XMLSTOCK_KEY").ok());

            let opts = search::SearchOptions {
                query: &query,
                count,
                json,
                source: &source,
                user: user.as_deref(),
                key: key.as_deref(),
                page,
                lr: lr.as_deref(),
                sortby: sortby.as_deref(),
                domain: domain.as_deref(),
                no_region,
            };
            search::search(&opts).await?;
        }
        Commands::Extract {
            urls,
            timeout,
            json,
            retry,
            parallel,
            proxy,
            proxy_file,
            article,
        } => {
            let mut proxies = proxy;
            if let Some(path) = proxy_file {
                let content = std::fs::read_to_string(&path)
                    .with_context(|| format!("failed to read proxy file {path}"))?;
                for line in content.lines() {
                    let line = line.trim();
                    if !line.is_empty() && !line.starts_with('#') {
                        proxies.push(line.to_string());
                    }
                }
            }
            extract::extract(urls, timeout, json, retry, parallel, proxies, article).await?;
        }
    }

    Ok(())
}
