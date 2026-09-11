# web-tools — Handoff

## Суть проекта

CLI инструмент на Rust для поиска в интернете и экстракта страниц в markdown
или в чистый текст статьи. Без MCP, один бинарник.

## Установка

```bash
cd ~/Projects/Personal/GitHub/web-tools
cargo install --path . --force      # кладёт бинарь в ~/.cargo/bin/web-tools
```

Для `--article` нужна **trafilatura** (main-content extraction):

```bash
uv tool install trafilatura
# если не в PATH:
export WEB_TOOLS_TRAFILATURA_BIN=$(uv tool dir)/trafilatura/bin/trafilatura
```

## Команды

```
web-tools search "<query>" [--source yandex|google|duckduckgo] [--lr 213] [--domain com]
                           [--count N] [--sortby rlv|tm] [--json]
web-tools extract <urls...> [--parallel N] [--timeout N] [--retry N] [--json]
                            [--proxy URL]... [--proxy-file FILE] [--article]
```

- `search` — Яндекс XML (РФ, `--lr`) / Google XML (мир, `--domain`) / DuckDuckGo
  (fallback). Credentials: `XMLSTOCK_USER` + `XMLSTOCK_KEY`.
- `extract` — HTML → markdown (встроенный конвертер) или только статья
  (`--article` → trafilatura).

## Прокси

- `-x/--proxy URL` (можно повторять) и `--proxy-file FILE` (по одному URL на строку).
- Несколько прокси → один reqwest-клиент на прокси, URL раздаются round-robin,
  параллелизм ограничен числом прокси (чтобы не долбить один exit).
- Без флагов используется системный `HTTP(S)_PROXY`.
- Источник пула — БД `proxy_db` (навык `proxy-import`), таблица `proxy`
  (`is_active`, `end_date`, `country_code`). **Прокси протухают по `end_date`** —
  пул нужно обновлять/продлевать.

## Только статья (`--article`) + метаданные

`--article` вызывает `trafilatura --json --no-comments --with-metadata` (HTML на
stdin) и режет boilerplate (меню, cookie-consent, промо, «related»). Результат
(`--json`) дополняется полями: `author`, `date`, `description`, `site`,
`categories`, `tags`, `language`. При недоступной/упавшей trafilatura — молчаливый
fallback на встроенный конвертер.

## Архитектура

```
src/
├── main.rs     # clap CLI: search | extract (--proxy/--proxy-file/--article)
├── search.rs   # Яндекс XML / Google XML / DuckDuckGo
└── extract.rs  # reqwest (прокси, retry, parallel) → markdown или trafilatura + meta
```

## Сделано

- [x] `cargo build --release` — скомпилирован
- [x] `search` — Яндекс XML / Google XML / DuckDuckGo
- [x] `extract` — reqwest + scraper, retry, parallel (semaphore)
- [x] Прокси: `-x/--proxy`, `--proxy-file` (round-robin по пулу)
- [x] `--article` — trafilatura + метаданные (author/date/description/site/…)
- [x] Бинарник установлен в `~/.cargo/bin/web-tools`
- [x] Subagent `web-tools` создан в `/home/user/.config/kilo/agents/web-tools.md`
- [x] Subagent зарегистрирован в `AGENTS.md` и `kilo.jsonc`

## Референсы

- `@/home/user/.config/kilo/skills/web-tools/SKILL.md` — навык (флаги, прокси, --article)
- `@/home/user/.config/kilo/AGENTS.md` — глобальные инструкции Kilo
- `@/home/user/.config/kilo/kilo.jsonc` — конфиг агентов
