# Лаунчер Alegacy

Tauri 2 + Rust, интерфейс на обычных HTML, CSS и JS в `src/`. Node.js не нужен. План работ: [PLAN.md](PLAN.md).

## Запуск из исходников

Нужны Rust и системные зависимости Tauri (на Linux: `webkit2gtk-4.1`).

```sh
cd src-tauri
cargo run
```

## Тесты

```sh
cd src-tauri
cargo test
```

## Где что лежит

- `src-tauri/servers.json`: список серверов.
- `src-tauri/src/profile.rs`: папка данных сервера, перенос настроек и входа в игру.
- `src-tauri/src/game.rs`: поиск игры и проверка, открыта ли она.
- `src-tauri/src/main.rs`: команды для интерфейса и запуск игры.

Данные лаунчера лежат в `~/.local/share/Alegacy` на Linux и `%APPDATA%\Alegacy` на Windows.
