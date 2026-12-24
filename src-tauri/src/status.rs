//! Онлайн сервера из общего списка Vintage Story. Список весит несколько мегабайт, поэтому страница спрашивает его редко.

use serde::Deserialize;
use serde_json::Value;
use std::{
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

const LIST: &str = "https://masterserver.vintagestory.at/api/v1/servers/list";
const DEFAULT_PORT: &str = "42420";
const MAX_SIZE: u64 = 32 * 1024 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_millis(2500);
/// Запрос статуса из протокола игры: длина кадра и пакет клиента с кодом 15. Число игроков сервер в ответ не сообщает.
const QUERY: [u8; 8] = [0, 0, 0, 4, 8, 15, 0x52, 0];

#[derive(Debug, Deserialize)]
struct List {
    data: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    #[serde(rename = "serverIP")]
    address: Option<String>,
    players: Option<Value>,
    #[serde(rename = "maxPlayers")]
    max_players: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Online {
    pub players: u32,
    pub max: u32,
}

pub struct Servers(Vec<Entry>);

fn with_port(address: &str) -> String {
    if address.contains(':') {
        address.to_string()
    } else {
        format!("{address}:{DEFAULT_PORT}")
    }
}

/// Список отдаёт числа то числом, то строкой.
fn number(value: Option<&Value>) -> u32 {
    let parsed = match value {
        Some(Value::Number(number)) => number.as_u64(),
        Some(Value::String(text)) => text.parse().ok(),
        _ => None,
    };
    parsed.and_then(|number| u32::try_from(number).ok()).unwrap_or(0)
}

impl Servers {
    fn parse(reader: impl Read) -> Result<Self, String> {
        let list: List = serde_json::from_reader(reader).map_err(|error| error.to_string())?;
        Ok(Self(list.data))
    }

    pub fn find(&self, address: &str) -> Option<Online> {
        let wanted = with_port(address);
        let entry = self.0.iter().find(|entry| entry.address.as_deref().map(with_port).as_deref() == Some(wanted.as_str()))?;
        Some(Online { players: number(entry.players.as_ref()), max: number(entry.max_players.as_ref()) })
    }
}

pub fn fetch() -> Result<Servers, String> {
    let response = ureq::get(LIST)
        .timeout(Duration::from_secs(20))
        .set("User-Agent", concat!("AlegacyLauncher/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|error| error.to_string())?;
    Servers::parse(response.into_reader().take(MAX_SIZE))
}

/// Отвечает только запущенная игра, поэтому это надёжнее пинга, который видит лишь машину.
pub fn probe(address: &str) -> bool {
    let answer = || -> std::io::Result<()> {
        let target = with_port(address).to_socket_addrs()?.next().ok_or(std::io::ErrorKind::NotFound)?;
        let mut stream = TcpStream::connect_timeout(&target, PROBE_TIMEOUT)?;
        stream.set_read_timeout(Some(PROBE_TIMEOUT))?;
        stream.set_write_timeout(Some(PROBE_TIMEOUT))?;
        stream.write_all(&QUERY)?;
        let mut head = [0; 4];
        stream.read_exact(&mut head)
    };
    answer().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn local_server(reply: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut query = [0; 8];
            stream.read_exact(&mut query).unwrap();
            assert_eq!(query, QUERY);
            stream.write_all(reply).unwrap();
        });
        address
    }

    #[test]
    fn game_answer_means_online() {
        assert!(probe(&local_server(&[0, 0, 0, 2, 66, 0])));
    }

    #[test]
    fn closed_connection_means_offline() {
        assert!(!probe(&local_server(b"")));
    }

    #[test]
    fn nothing_listening_means_offline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        drop(listener);
        assert!(!probe(&address));
    }

    const LIST_JSON: &str = r#"{ "status": "ok", "data": [
        { "serverName": "Другой", "serverIP": "1.2.3.4:42420", "players": 1, "maxPlayers": "8" },
        { "serverName": "ALEGACY MMORPG", "serverIP": "5.231.108.228:42420", "players": 7, "maxPlayers": "35", "mods": [] },
        { "serverName": "Без порта", "serverIP": "9.9.9.9", "players": "3", "maxPlayers": 10 },
        { "serverName": "Без адреса" }
    ] }"#;

    fn servers() -> Servers {
        Servers::parse(LIST_JSON.as_bytes()).unwrap()
    }

    #[test]
    fn finds_server_by_address_without_port() {
        assert_eq!(servers().find("5.231.108.228"), Some(Online { players: 7, max: 35 }));
    }

    #[test]
    fn listed_address_without_port_uses_default() {
        assert_eq!(servers().find("9.9.9.9:42420"), Some(Online { players: 3, max: 10 }));
    }

    #[test]
    fn other_port_is_another_server() {
        assert_eq!(servers().find("5.231.108.228:9020"), None);
    }

    #[test]
    fn broken_list_is_an_error() {
        assert!(Servers::parse(&b"<html>"[..]).is_err());
        assert!(Servers::parse(&br#"{ "status": "ok" }"#[..]).is_err());
    }
}
