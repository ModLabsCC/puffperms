//! What the plugin shares with the website of LuckPerms: it puts data there under a code, reads it
//! again, and talks to an open web editor. Translations come from there, too.
//!
//! Servers on Puffcube cannot reach the internet, so Puffcube passes this on.

pub mod crypto;

use std::io::Read;
use std::time::Duration;

use flate2::Compression;
use flate2::read::{GzDecoder, GzEncoder};
use serde_json::Value;

use crate::core::config::Config;
use crate::net::{self, Reply, Socket, request};
use crate::puffcube::{Found, Puffcube};

const LIMIT: Duration = Duration::from_secs(30);
/// Data that is bigger than this once it is unpacked is not read
const MAX_UNPACKED: u64 = 64 * 1024 * 1024;

/// Why the website cannot be reached
#[derive(Debug, PartialEq, Eq)]
pub enum WebError {
    /// It answered with this
    Status(u16),
    Unreachable(String),
}

impl WebError {
    /// What a status means, in a few words
    pub fn reason(status: u16) -> &'static str {
        match status {
            400 => "Bad Request",
            403 => "Forbidden",
            404 => "Not Found",
            413 => "Content Too Large",
            429 => "Too Many Requests",
            500 => "Internal Server Error",
            502 => "Bad Gateway",
            503 => "Service Unavailable",
            504 => "Gateway Timeout",
            _ => "Error",
        }
    }
}

type Result<T> = std::result::Result<T, WebError>;

/// The addresses of all services
#[derive(Debug, PartialEq, Eq)]
pub struct Web {
    upload: String,
    /// The code comes after this
    content: String,
    create: String,
    /// The name of the channel comes after this
    socket: String,
    /// The list of all translations
    pub languages: String,
    /// The language comes after this
    pub language: String,
}

impl Web {
    pub fn new(config: &Config, puffcube: &Puffcube, found: &Found) -> Self {
        let usual = Config::default();
        let has_relay = matches!(found, Found::Network(_) | Found::Alone);
        let relay = &puffcube.address;
        let with_slash = |url: &str| format!("{}/", url.trim_end_matches('/'));
        let (upload, content) = if has_relay && config.bytebin_url == usual.bytebin_url {
            let content = format!("{relay}/luckperms/content");
            (content.clone(), content + "/")
        } else {
            let url = with_slash(&config.bytebin_url);
            (format!("{url}post"), url)
        };
        let (create, socket) = if has_relay && config.bytesocks_url == usual.bytesocks_url {
            let socket = format!("{relay}/luckperms/socket");
            (socket.clone(), socket + "/")
        } else {
            let url = with_slash(&config.bytesocks_url);
            (format!("{url}create"), url)
        };
        let (languages, language) = if has_relay {
            let page = format!("{relay}/luckperms/translation");
            (format!("{page}s"), page + "/")
        } else {
            let site = "https://metadata.luckperms.net";
            (
                format!("{site}/data/translations"),
                format!("{site}/translation/"),
            )
        };
        Self {
            languages,
            language,
            upload,
            content,
            create,
            // `https` becomes `wss`, and `http` becomes `ws`
            socket: socket.replacen("http", "ws", 1),
        }
    }

    async fn request(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<Vec<u8>>,
    ) -> Result<Reply> {
        let reply = request(method, url, headers, body, LIMIT).await;
        let reply = reply.map_err(WebError::Unreachable)?;
        if reply.is_ok() {
            Ok(reply)
        } else {
            Err(WebError::Status(reply.status))
        }
    }

    /// The code or name that a service gave
    fn name(reply: &Reply) -> Result<String> {
        let name = reply.header("location").unwrap_or_default();
        let name = name.rsplit('/').next().unwrap_or_default();
        if is_code(name) {
            Ok(name.to_owned())
        } else {
            Err(WebError::Unreachable("the answer has no code".to_owned()))
        }
    }

    /// Puts data on the website and gives the code for it
    pub async fn upload(&self, data: &Value) -> Result<String> {
        let headers = [
            ("content-type", "application/json"),
            ("content-encoding", "gzip"),
        ];
        let body = pack(data).map_err(WebError::Unreachable)?;
        let reply = Self::request("POST", &self.upload, &headers, Some(body)).await?;
        Self::name(&reply)
    }

    pub async fn download(&self, code: &str) -> Result<Value> {
        let url = format!("{}{code}", self.content);
        let reply = Self::request("GET", &url, &[], None).await?;
        unpack(&reply.body).map_err(WebError::Unreachable)
    }

    /// Opens a channel for a web editor. Gives its name, too
    pub async fn open_channel(&self) -> Result<(String, Socket)> {
        let reply = Self::request("GET", &self.create, &[], None).await?;
        let name = Self::name(&reply)?;
        let socket = net::open_socket(&format!("{}{name}", self.socket)).await;
        Ok((name, socket.map_err(WebError::Unreachable)?))
    }
}

/// Whether this can be the code of something on the website
pub fn is_code(code: &str) -> bool {
    (1..=32).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

pub fn pack(data: &Value) -> net::Result<Vec<u8>> {
    let json = serde_json::to_vec(data).map_err(net::text)?;
    let mut out = Vec::new();
    GzEncoder::new(&json[..], Compression::default())
        .read_to_end(&mut out)
        .map_err(net::text)?;
    Ok(out)
}

/// Reads JSON, which can be compressed
pub fn unpack(bytes: &[u8]) -> net::Result<Value> {
    let read = |bytes: &[u8]| serde_json::from_slice(bytes).map_err(net::text);
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return read(bytes);
    }
    let mut out = Vec::new();
    let mut input = GzDecoder::new(bytes).take(MAX_UNPACKED + 1);
    input.read_to_end(&mut out).map_err(net::text)?;
    if out.len() as u64 > MAX_UNPACKED {
        return Err("this is too big".to_owned());
    }
    read(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::puffcube::Place;
    use serde_json::json;

    #[test]
    fn puffcube_passes_it_on() {
        let puffcube = Puffcube::default();
        let config = Config::default();
        let web = Web::new(&config, &puffcube, &Found::Nothing);
        assert_eq!(web.upload, "https://usercontent.luckperms.net/post");
        assert_eq!(web.content, "https://usercontent.luckperms.net/");
        assert_eq!(web.create, "https://usersockets.luckperms.net/create");
        assert_eq!(web.socket, "wss://usersockets.luckperms.net/");
        assert_eq!(web.language, "https://metadata.luckperms.net/translation/");

        let place = Place {
            name: "a-1".into(),
            group: "a".into(),
        };
        for found in [Found::Alone, Found::Network(place)] {
            let web = Web::new(&config, &puffcube, &found);
            assert_eq!(web.upload, "http://127.0.0.1:8080/luckperms/content");
            assert_eq!(web.content, "http://127.0.0.1:8080/luckperms/content/");
            assert_eq!(web.create, "http://127.0.0.1:8080/luckperms/socket");
            assert_eq!(web.socket, "ws://127.0.0.1:8080/luckperms/socket/");
            assert_eq!(
                web.languages,
                "http://127.0.0.1:8080/luckperms/translations"
            );
            assert_eq!(web.language, "http://127.0.0.1:8080/luckperms/translation/");
        }

        // Somebody has a bytebin of their own
        let config = Config::parse("bytebin-url: http://bin").unwrap();
        let web = Web::new(&config, &puffcube, &Found::Alone);
        assert_eq!(web.upload, "http://bin/post");
        assert_eq!(web.create, "http://127.0.0.1:8080/luckperms/socket");
    }

    #[test]
    fn data_is_packed() {
        let data = json!({"a": ["ü", 1, null]});
        assert_eq!(unpack(&pack(&data).unwrap()), Ok(data.clone()));
        assert_eq!(unpack(data.to_string().as_bytes()), Ok(data));
        assert!(unpack(b"\x1f\x8bnothing").is_err());
        assert!(is_code("aB3") && !is_code("") && !is_code("a/b") && !is_code("..%2f"));
    }
}
