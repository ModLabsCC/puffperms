//! What tests use instead of the server.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{Reply, Result, Stream, Url, text};

pub async fn sleep(time: Duration) {
    tokio::time::sleep(time).await;
}

pub fn spawn(task: impl Future<Output = ()> + 'static) {
    tokio::task::spawn_local(task);
}

pub async fn connect(host: &str, port: u16) -> Result<Stream> {
    let stream = tokio::net::TcpStream::connect((host, port)).await;
    Ok(Box::new(stream.map_err(text)?))
}

pub async fn request(
    method: &str,
    url: &Url<'_>,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
) -> Result<Reply> {
    if url.secure {
        return Err("tests do not use the real web".into());
    }
    let (host, port) = super::split_address(url.authority, 80)?;
    let mut stream = connect(host, port).await?;
    let mut head = format!(
        "{method} {} HTTP/1.1\r\nhost: {}\r\nconnection: close\r\n",
        url.path, url.authority
    );
    for (name, value) in headers {
        head += &format!("{name}: {value}\r\n");
    }
    stream
        .write_all(format!("{head}\r\n").as_bytes())
        .await
        .map_err(text)?;
    stream
        .write_all(&body.unwrap_or_default())
        .await
        .map_err(text)?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.map_err(text)?;
    let end = answer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or("no answer")?;
    let head = String::from_utf8_lossy(&answer[..end]).into_owned();
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split(' ').nth(1)?.parse().ok())
        .ok_or("no status")?;
    let mut reply = Reply {
        status,
        headers: lines
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
        body: answer[end + 4..].to_vec(),
    };
    if reply.header("transfer-encoding") == Some("chunked") {
        reply.body = unchunk(&reply.body);
    }
    Ok(reply)
}

fn unchunk(mut input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(end) = input.windows(2).position(|window| window == b"\r\n") {
        let size = std::str::from_utf8(&input[..end])
            .ok()
            .and_then(|size| usize::from_str_radix(size, 16).ok())
            .unwrap_or(0);
        if size == 0 {
            break;
        }
        out.extend_from_slice(&input[end + 2..end + 2 + size]);
        input = &input[end + 4 + size..];
    }
    out
}
