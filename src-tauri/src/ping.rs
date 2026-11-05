//! Пинг через системную утилиту: ей не нужны особые права. Время TCP-подключения не годится,
//! потому что соединение может принять маршрутизатор или прокси на пути, и получится ложный ноль.

use std::process::{Command, Stdio};

/// Адрес сервера может содержать порт, а утилите нужен только хост.
fn host(address: &str) -> &str {
    address.split(':').next().unwrap_or(address)
}

fn value_of(token: &str) -> Option<u32> {
    let start = token.find(['=', '<'])? + 1;
    let rest = &token[start..];
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
    let ms: f64 = rest[..end].parse().ok()?;
    Some((ms.round() as u32).max(1))
}

/// Подписи зависят от языка системы, но `TTL=` есть везде. На Linux время идёт после него, на Windows перед ним.
fn parse(output: &str) -> Option<u32> {
    output.lines().find_map(|line| {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let ttl = tokens.iter().position(|token| token.to_ascii_lowercase().starts_with("ttl="))?;
        tokens
            .get(ttl + 1)
            .and_then(|token| value_of(token))
            .or_else(|| value_of(tokens.get(ttl.checked_sub(1)?)?))
    })
}

fn command(host: &str) -> Command {
    let mut command = Command::new("ping");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.args(["-n", "1", "-w", "2000", host]).creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    command.args(["-c", "1", "-W", "2", "-n", host]).env("LC_ALL", "C");
    command
}

/// `None` значит «нет ответа»: сервер при этом может работать, ICMP часто закрыт.
pub fn measure(address: &str) -> Option<u32> {
    let output = command(host(address)).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    parse(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "нужна системная утилита ping"]
    fn measures_localhost() {
        assert!(measure("127.0.0.1:42420").is_some());
    }

    #[test]
    fn host_drops_port() {
        assert_eq!(host("5.252.100.210:9020"), "5.252.100.210");
        assert_eq!(host("5.231.108.228"), "5.231.108.228");
    }

    #[test]
    fn parses_linux_output() {
        let output = "PING 1.2.3.4 56(84) bytes of data.\n64 bytes from 1.2.3.4: icmp_seq=1 ttl=58 time=85.6 ms\n";
        assert_eq!(parse(output), Some(86));
    }

    #[test]
    fn parses_windows_output_in_any_language() {
        assert_eq!(parse("Reply from 1.2.3.4: bytes=32 time=12ms TTL=56\n"), Some(12));
        assert_eq!(parse("Ответ от 1.2.3.4: число байт=32 время=12мс TTL=56\n"), Some(12));
        assert_eq!(parse("Reply from 1.2.3.4: bytes=32 time<1ms TTL=56\n"), Some(1));
    }

    #[test]
    fn failed_ping_has_no_value() {
        assert_eq!(parse("Request timed out.\n"), None);
        assert_eq!(parse("Reply from 1.2.3.4: TTL expired in transit.\n"), None);
        assert_eq!(parse("1 packets transmitted, 0 received, 100% packet loss, time 0ms\n"), None);
    }
}
