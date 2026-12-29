//! Connections and web requests. Inside of Puffkin they go through the server, which only lets
//! them out with the permission of the owner. Tests use normal sockets.

#[cfg(target_family = "wasm")]
#[path = "wasm.rs"]
mod imp;

#[cfg(not(target_family = "wasm"))]
#[path = "native.rs"]
mod imp;

use std::fmt::Display;
use std::pin::pin;
use std::time::Duration;

use futures_util::future::{Either, select};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};

pub use imp::{Socket, sleep, spawn};

pub type Result<T, E = String> = std::result::Result<T, E>;

/// A connection to a database or a broker
pub trait Connection: AsyncRead + AsyncWrite + Unpin + 'static {}

impl<T: AsyncRead + AsyncWrite + Unpin + 'static> Connection for T {}

pub type Stream = Box<dyn Connection>;

pub const USER_AGENT: &str = concat!("puffperms/", env!("CARGO_PKG_VERSION"));

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Gives up after a while
pub async fn within<T>(
    limit: Duration,
    what: &str,
    task: impl Future<Output = Result<T>>,
) -> Result<T> {
    match select(pin!(task), pin!(sleep(limit))).await {
        Either::Left((result, _)) => result,
        Either::Right(_) => Err(format!(
            "{what} took longer than {} seconds",
            limit.as_secs()
        )),
    }
}

/// Connects to `host`, `host:port` or `[ipv6]:port`
pub async fn connect(address: &str, default_port: u16) -> Result<Stream> {
    let (host, port) = split_address(address, default_port)?;
    let task = async {
        imp::connect(host, port)
            .await
            .map_err(|error| format!("cannot connect to {host}:{port}: {error}"))
    };
    within(CONNECT_TIMEOUT, "connecting", task).await
}

pub fn split_address(address: &str, default_port: u16) -> Result<(&str, u16)> {
    let address = address.trim();
    let port = |port: &str| port.parse().map_err(|_| format!("{port} is not a port"));
    if let Some((host, rest)) = address.strip_prefix('[').and_then(|a| a.split_once(']')) {
        return Ok((host, rest.strip_prefix(':').map_or(Ok(default_port), port)?));
    }
    match address.split_once(':') {
        Some((host, rest)) if !rest.contains(':') => Ok((host, port(rest)?)),
        _ => Ok((address, default_port)),
    }
}

/// An answer from the web
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(other, _)| other.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json(&self) -> Result<Value> {
        serde_json::from_slice(&self.body)
            .map_err(|error| format!("the answer is no JSON: {error}"))
    }
}

pub struct Url<'a> {
    pub secure: bool,
    /// Host and port
    pub authority: &'a str,
    /// Starts with a slash
    pub path: &'a str,
}

impl<'a> Url<'a> {
    pub fn parse(url: &'a str) -> Result<Self> {
        let (scheme, rest) = url
            .split_once("://")
            .ok_or_else(|| format!("{url} is not an address"))?;
        let secure = match scheme {
            "https" => true,
            "http" => false,
            _ => return Err(format!("{url} is not an address")),
        };
        let (authority, path) = rest.find('/').map_or((rest, "/"), |at| rest.split_at(at));
        Ok(Self {
            secure,
            authority,
            path,
        })
    }
}

/// Sends a request and waits for the whole answer
pub async fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<Vec<u8>>,
    limit: Duration,
) -> Result<Reply> {
    let url = Url::parse(url)?;
    let mut all: Vec<(String, String)> = vec![("user-agent".into(), USER_AGENT.into())];
    all.extend(
        headers
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into())),
    );
    if let Some(body) = &body {
        all.push(("content-length".into(), body.len().to_string()));
    }
    within(limit, "the request", imp::request(method, &url, all, body)).await
}

/// Opens a WebSocket at an address that starts with `ws://` or `wss://`
pub async fn open_socket(url: &str) -> Result<Socket> {
    within(CONNECT_TIMEOUT, "the connection", Socket::open(url)).await
}

pub(crate) fn text(error: impl Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_can_have_a_port() {
        assert_eq!(split_address("localhost", 5432), Ok(("localhost", 5432)));
        assert_eq!(split_address("127.0.0.1:99", 5432), Ok(("127.0.0.1", 99)));
        assert_eq!(split_address("[::1]:99", 5432), Ok(("::1", 99)));
        assert_eq!(split_address("::1", 5432), Ok(("::1", 5432)));
        assert!(split_address("a:b", 1).is_err());
    }
}
