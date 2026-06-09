# web-tools — Handoff

## Суть проекта

CLI инструмент на Rust для поиска в интернете и экстракта страниц в markdown.
Без MCP, без зависимостей, один бинарник.

## Архитектура

```
/home/user/web-tools/
├── Cargo.toml      # зависимости: clap, tokio, reqwest, scraper, serde, anyhow, futures
├── src/
│   ├── main.rs     # CLI entry: search <query> | extract <urls>
│   ├── search.rs   # DuckDuckGo поиск (написан)
│   └── extract.rs  # HTML → markdown + retry + parallel (НЕ НАПИСАН)
```

## Сделано

- [x] `Cargo.toml` — все зависимости
- [x] `src/main.rs` — clap CLI (search + extract команды)
- [x] `src/search.rs` — поиск через DuckDuckGo (html.duckduckgo.com), парсинг HTML
- [x] `src/extract.rs` — экстракт URL → markdown (reqwest + scraper, retry, parallel через futures::join_all, timeout)
- [x] `cargo build --release` — скомпилирован
- [x] Бинарник установлен в `~/.cargo/bin/web-tools`
- [x] Subagent `web-tools` создан в `/home/user/.config/kilo/agents/web-tools.md`
- [x] Subagent зарегистрирован в `AGENTS.md` и `kilo.jsonc`

## Осталось

_(ничего — всё сделано)_

## Референсы

- `@/home/user/.kilo/gccd.md` — фреймворк для постановки задач (Goal/Context/Constraints/Done when)
- `@/home/user/.config/kilo/AGENTS.md` — глобальные инструкции Kilo
- `@/home/user/.config/kilo/kilo.jsonc` — конфиг агентов
