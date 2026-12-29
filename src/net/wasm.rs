//! Connections and requests inside of Puffkin.

use std::net::IpAddr;
use std::time::Duration;

use puffkin_plugin_api::{WebSocket, WebsocketMessage};
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex, split};
use wasip3::clocks::monotonic_clock;
use wasip3::http::client;
use wasip3::http::types::{Fields, Method, Request, Response, Scheme};
use wasip3::sockets::ip_name_lookup::resolve_addresses;
use wasip3::sockets::types::{
    IpAddress, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress, TcpSocket,
};
use wasip3::wit_bindgen::{StreamResult, spawn_local};
use wasip3::{wit_future, wit_stream};

use super::{Reply, Result, Stream, USER_AGENT, Url};

pub async fn sleep(time: Duration) {
    monotonic_clock::wait_for(u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)).await;
}

pub fn spawn(task: impl Future<Output = ()> + 'static) {
    puffkin_plugin_api::scheduler::spawn(task);
}

async fn resolve(host: &str) -> Result<IpAddress> {
    // Most servers have no name service for themselves
    let host = if host == "localhost" {
        "127.0.0.1"
    } else {
        host
    };
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(match ip {
            IpAddr::V4(ip) => IpAddress::Ipv4(ip.octets().into()),
            IpAddr::V6(ip) => IpAddress::Ipv6(ip.segments().into()),
        });
    }
    let addresses = resolve_addresses(host.to_owned())
        .await
        .map_err(|error| format!("{error:?}"))?;
    let v4 = addresses
        .iter()
        .find(|address| matches!(address, IpAddress::Ipv4(_)))
        .copied();
    v4.or_else(|| addresses.first().copied())
        .ok_or_else(|| "this name has no address".to_owned())
}

pub async fn connect(host: &str, port: u16) -> Result<Stream> {
    let (family, address) = match resolve(host).await? {
        IpAddress::Ipv4(address) => (
            IpAddressFamily::Ipv4,
            IpSocketAddress::Ipv4(Ipv4SocketAddress { port, address }),
        ),
        IpAddress::Ipv6(address) => (
            IpAddressFamily::Ipv6,
            IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port,
                flow_info: 0,
                address,
                scope_id: 0,
            }),
        ),
    };
    let socket = TcpSocket::create(family).map_err(|error| format!("{error:?}"))?;
    socket
        .connect(address)
        .await
        .map_err(|error| format!("{error:?}"))?;

    let (ours, theirs) = duplex(64 * 1024);
    let (mut from_us, mut to_us) = split(theirs);
    let (mut out, outgoing) = wit_stream::new();
    let sent = socket.send(outgoing);
    let (mut incoming, _) = socket.receive();
    spawn_local(async move {
        let mut buffer = vec![0; 16 * 1024];
        while let Ok(length @ 1..) = from_us.read(&mut buffer).await {
            if !out.write_all(buffer[..length].to_vec()).await.is_empty() {
                break;
            }
        }
        drop(out);
        let _ = sent.await;
    });
    spawn_local(async move {
        let mut result = StreamResult::Complete(0);
        while !matches!(result, StreamResult::Dropped) {
            let data;
            (result, data) = incoming.read(Vec::with_capacity(16 * 1024)).await;
            if to_us.write_all(&data).await.is_err() {
                break;
            }
        }
        let _ = to_us.shutdown().await;
        drop(socket);
    });
    Ok(Box::new(ours))
}

pub async fn request(
    method: &str,
    url: &Url<'_>,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
) -> Result<Reply> {
    let headers: Vec<_> = headers
        .into_iter()
        .map(|(name, value)| (name, value.into_bytes()))
        .collect();
    let headers = Fields::from_list(&headers).map_err(|error| format!("{error:?}"))?;
    let (mut writer, contents) = wit_stream::new();
    let (_, trailers) = wit_future::new(|| Ok(None));
    let (request, _sent) =
        Request::new(headers, body.is_some().then_some(contents), trailers, None);
    let method = match method {
        "GET" => Method::Get,
        "POST" => Method::Post,
        "PUT" => Method::Put,
        "DELETE" => Method::Delete,
        other => Method::Other(other.to_owned()),
    };
    let scheme = if url.secure {
        Scheme::Https
    } else {
        Scheme::Http
    };
    request
        .set_method(&method)
        .and_then(|()| request.set_scheme(Some(&scheme)))
        .and_then(|()| request.set_authority(Some(url.authority)))
        .and_then(|()| request.set_path_with_query(Some(url.path)))
        .map_err(|()| "this is not an address".to_owned())?;
    if let Some(body) = body {
        spawn_local(async move {
            writer.write_all(body).await;
        });
    }
    let response = client::send(request)
        .await
        .map_err(|error| format!("{error:?}"))?;
    let status = response.get_status_code();
    let headers = response
        .get_headers()
        .copy_all()
        .into_iter()
        .map(|(name, value)| (name, String::from_utf8_lossy(&value).into_owned()))
        .collect();
    let (done, result) = wit_future::new(|| Ok(()));
    let (stream, _trailers) = Response::consume_body(response, result);
    let body = stream.collect().await;
    drop(done);
    Ok(Reply {
        status,
        headers,
        body,
    })
}

/// A WebSocket that sends and receives text
pub struct Socket(WebSocket);

impl Socket {
    pub async fn open(url: &str) -> Result<Self> {
        let headers = vec![("User-Agent".to_owned(), USER_AGENT.to_owned())];
        WebSocket::connect(url.to_owned(), headers).await.map(Self)
    }

    pub async fn send(&self, message: String) -> Result<()> {
        self.0.send(WebsocketMessage::Text(message)).await
    }

    /// The next message, or nothing once the connection is over
    pub async fn receive(&self) -> Option<String> {
        loop {
            match self.0.receive().await {
                Ok(Some(WebsocketMessage::Text(message))) => return Some(message),
                Ok(Some(WebsocketMessage::Binary(_))) => {}
                Ok(None) | Err(_) => return None,
            }
        }
    }

    pub async fn close(&self) {
        self.0.close().await;
    }
}
