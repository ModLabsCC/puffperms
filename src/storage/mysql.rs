//! The part of the protocol of MySQL and MariaDB that puffperms needs.
//! See <https://dev.mysql.com/doc/dev/mysql-server/latest/PAGE_PROTOCOL.html>

use rsa::pkcs8::DecodePublicKey;
use sha1::{Digest, Sha1};
use sha2::Sha256;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::sql::{Failure, Param, Row};
use crate::core::random;
use crate::net::{Result, Stream, text};

const MAX_PACKET: usize = 0xff_ffff;
/// `utf8mb4_general_ci`, which both of them know
const CHARSET: u8 = 45;

mod can {
    pub const LONG_PASSWORD: u32 = 1;
    pub const CONNECT_WITH_DB: u32 = 1 << 3;
    pub const PROTOCOL_41: u32 = 1 << 9;
    pub const TRANSACTIONS: u32 = 1 << 13;
    pub const SECURE_CONNECTION: u32 = 1 << 15;
    pub const PLUGIN_AUTH: u32 = 1 << 19;
}

pub struct Client {
    stream: Stream,
    sequence: u8,
}

/// Reads a packet from the start to the end
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        if length > self.0.len() {
            return Err("the database sent only a part of an answer".into());
        }
        let (taken, rest) = self.0.split_at(length);
        self.0 = rest;
        Ok(taken)
    }

    fn number(&mut self, bytes: usize) -> Result<u64> {
        let bytes = self.take(bytes)?;
        Ok(bytes
            .iter()
            .rev()
            .fold(0, |sum, &byte| sum << 8 | u64::from(byte)))
    }

    /// Text that ends with a zero
    fn text(&mut self) -> Result<&'a [u8]> {
        let end = self.0.iter().position(|&byte| byte == 0);
        let text = self.take(end.unwrap_or(self.0.len()))?;
        let _ = self.take(1);
        Ok(text)
    }

    /// Nothing for NULL
    fn length(&mut self) -> Result<Option<usize>> {
        let length = match self.number(1)? {
            0xfb => return Ok(None),
            0xfc => self.number(2)?,
            0xfd => self.number(3)?,
            0xfe => self.number(8)?,
            length => length,
        };
        usize::try_from(length).map(Some).map_err(text)
    }
}

/// What an error packet says
fn error(packet: &[u8]) -> String {
    let mut message = packet.get(3..).unwrap_or_default();
    if message.first() == Some(&b'#') {
        message = message.get(6..).unwrap_or_default();
    }
    String::from_utf8_lossy(message).into_owned()
}

fn xor(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b.iter().cycle()).map(|(a, b)| a ^ b).collect()
}

/// Proves that we know the password without sending it
fn scramble(plugin: &str, password: &str, nonce: &[u8]) -> Result<Vec<u8>> {
    if password.is_empty() {
        return Ok(Vec::new());
    }
    match plugin {
        "mysql_native_password" => {
            let once = Sha1::digest(password.as_bytes());
            let twice = Sha1::digest(once);
            let hash = Sha1::new()
                .chain_update(nonce)
                .chain_update(twice)
                .finalize();
            Ok(xor(&once, &hash))
        }
        "caching_sha2_password" => {
            let once = Sha256::digest(password.as_bytes());
            let twice = Sha256::digest(once);
            let hash = Sha256::new()
                .chain_update(twice)
                .chain_update(nonce)
                .finalize();
            Ok(xor(&once, &hash))
        }
        other => Err(format!(
            "the user logs in with {other}, but puffperms only knows caching_sha2_password and \
             mysql_native_password"
        )),
    }
}

struct Random;

impl rsa::rand_core::RngCore for Random {
    fn next_u32(&mut self) -> u32 {
        u32::from_le_bytes(random::bytes())
    }

    fn next_u64(&mut self) -> u64 {
        u64::from_le_bytes(random::bytes())
    }

    fn fill_bytes(&mut self, out: &mut [u8]) {
        for chunk in out.chunks_mut(32) {
            chunk.copy_from_slice(&random::bytes::<32>()[..chunk.len()]);
        }
    }

    fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), rsa::rand_core::Error> {
        self.fill_bytes(out);
        Ok(())
    }
}

impl rsa::rand_core::CryptoRng for Random {}

impl Client {
    pub async fn login(stream: Stream, user: &str, password: &str, database: &str) -> Result<Self> {
        let mut client = Self {
            stream,
            sequence: 0,
        };
        let greeting = client.read().await?;
        if greeting.first() == Some(&0xff) {
            return Err(error(&greeting));
        }
        let mut reader = Reader(&greeting);
        if reader.number(1)? != 10 {
            return Err("this is no MySQL or MariaDB that puffperms can talk to".into());
        }
        reader.text()?;
        reader.take(4)?;
        let mut nonce = reader.take(8)?.to_vec();
        // Two parts of what the server can, its charset and status, and unused bytes
        reader.take(1 + 2 + 1 + 2 + 2)?;
        let length = reader.number(1)?;
        reader.take(10)?;
        let rest = usize::try_from(length)
            .unwrap_or(0)
            .saturating_sub(8)
            .max(13);
        nonce.extend_from_slice(reader.take(rest)?);
        nonce.truncate(20);
        let mut plugin = String::from_utf8_lossy(reader.text()?).into_owned();
        if plugin.is_empty() {
            plugin = "mysql_native_password".into();
        }

        // If puffperms does not know this one, the server can still choose another one
        let proof = scramble(&plugin, password, &nonce).unwrap_or_default();
        let mut flags = can::LONG_PASSWORD
            | can::PROTOCOL_41
            | can::TRANSACTIONS
            | can::SECURE_CONNECTION
            | can::PLUGIN_AUTH;
        if !database.is_empty() {
            flags |= can::CONNECT_WITH_DB;
        }
        let mut answer = flags.to_le_bytes().to_vec();
        answer.extend((MAX_PACKET as u32).to_le_bytes());
        answer.push(CHARSET);
        answer.extend([0; 23]);
        answer.extend(user.as_bytes());
        answer.push(0);
        answer.push(proof.len() as u8);
        answer.extend(&proof);
        if !database.is_empty() {
            answer.extend(database.as_bytes());
            answer.push(0);
        }
        answer.extend(plugin.as_bytes());
        answer.push(0);
        client.write(&answer).await?;
        client.prove(password, plugin, nonce).await?;
        Ok(client)
    }

    /// Goes on with the login until the server is happy
    async fn prove(
        &mut self,
        password: &str,
        mut plugin: String,
        mut nonce: Vec<u8>,
    ) -> Result<()> {
        loop {
            let packet = self.read().await?;
            match packet.first() {
                Some(0) => return Ok(()),
                Some(0xff) => return Err(error(&packet)),
                Some(0xfe) => {
                    let mut reader = Reader(&packet[1..]);
                    plugin = String::from_utf8_lossy(reader.text()?).into_owned();
                    nonce = reader.0.to_vec();
                    nonce.truncate(20);
                    let proof = scramble(&plugin, password, &nonce)?;
                    self.write(&proof).await?;
                }
                // The server remembers the password, the end comes next
                Some(1) if packet.get(1) == Some(&3) => {}
                // It wants the password itself. Without TLS, that needs its key
                Some(1) if packet.get(1) == Some(&4) => {
                    self.write(&[2]).await?;
                    let key = self.read().await?;
                    if key.first() != Some(&1) {
                        return Err(error(&key));
                    }
                    let key = std::str::from_utf8(&key[1..]).map_err(text)?;
                    let key = rsa::RsaPublicKey::from_public_key_pem(key.trim()).map_err(text)?;
                    let secret = xor(format!("{password}\0").as_bytes(), &nonce);
                    let secret = key
                        .encrypt(&mut Random, rsa::Oaep::new::<Sha1>(), &secret)
                        .map_err(text)?;
                    self.write(&secret).await?;
                }
                _ => return Err(format!("cannot log in with {plugin}")),
            }
        }
    }

    async fn read(&mut self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            let mut head = [0; 4];
            self.stream.read_exact(&mut head).await.map_err(text)?;
            self.sequence = head[3].wrapping_add(1);
            let length = u32::from_le_bytes([head[0], head[1], head[2], 0]) as usize;
            let start = out.len();
            out.resize(start + length, 0);
            self.stream
                .read_exact(&mut out[start..])
                .await
                .map_err(text)?;
            if length < MAX_PACKET {
                return Ok(out);
            }
        }
    }

    async fn write(&mut self, packet: &[u8]) -> Result<()> {
        if packet.len() >= MAX_PACKET {
            return Err("this is too much for one statement".into());
        }
        let mut out = (packet.len() as u32).to_le_bytes();
        out[3] = self.sequence;
        self.stream.write_all(&out).await.map_err(text)?;
        self.stream.write_all(packet).await.map_err(text)?;
        self.stream.flush().await.map_err(text)
    }

    pub async fn query(&mut self, sql: &str) -> Result<Vec<Row>, Failure> {
        self.sequence = 0;
        let mut packet = vec![3];
        packet.extend(sql.as_bytes());
        self.write(&packet).await.map_err(Failure::Broken)?;
        let first = self.read().await.map_err(Failure::Broken)?;
        match first.first() {
            Some(0) => return Ok(Vec::new()),
            Some(0xff) => return Err(Failure::Refused(error(&first))),
            // The server asks for a file of ours, which it never gets
            Some(0xfb) | None => return Err(Failure::Broken("a strange answer".into())),
            Some(_) => {}
        }
        let columns = Reader(&first).length().map_err(Failure::Broken)?;
        let columns = columns.unwrap_or(0);
        // What the columns are called, and an end
        for _ in 0..=columns {
            self.read().await.map_err(Failure::Broken)?;
        }
        let mut rows = Vec::new();
        loop {
            let packet = self.read().await.map_err(Failure::Broken)?;
            match packet.first() {
                Some(0xfe) if packet.len() < 9 => return Ok(rows),
                Some(0xff) => return Err(Failure::Refused(error(&packet))),
                _ => {}
            }
            let mut reader = Reader(&packet);
            let row = (0..columns)
                .map(|_| {
                    let Some(length) = reader.length()? else {
                        return Ok(None);
                    };
                    let value = reader.take(length)?;
                    Ok(Some(String::from_utf8_lossy(value).into_owned()))
                })
                .collect::<Result<Row>>();
            rows.push(row.map_err(Failure::Broken)?);
        }
    }
}

/// Puts the values into a statement. Text becomes hexadecimal, so nothing in it can be understood as
/// a part of the statement
pub fn fill_in(sql: &str, params: &[Param]) -> String {
    let mut out = String::with_capacity(sql.len() + params.len() * 32);
    let mut params = params.iter();
    for part in sql.split_inclusive('?') {
        let Some(part) = part.strip_suffix('?') else {
            out.push_str(part);
            continue;
        };
        out.push_str(part);
        match params.next() {
            Some(Param::Text(text)) => {
                out += &format!("_utf8mb4 X'{}'", random::hex(text.as_bytes()));
            }
            Some(Param::Int(number)) => out += &number.to_string(),
            Some(Param::Bool(value)) => out.push(if *value { '1' } else { '0' }),
            None => out.push_str("NULL"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_cannot_break_out() {
        let params = ["' OR 1=1; -- ?".into(), 5.into(), true.into()];
        assert_eq!(
            fill_in("a=? AND b=? AND c=?", &params),
            "a=_utf8mb4 X'27204f5220313d313b202d2d203f' AND b=5 AND c=1"
        );
    }

    #[test]
    fn passwords_are_not_sent() {
        let nonce = [7; 20];
        let native = scramble("mysql_native_password", "secret", &nonce).unwrap();
        assert_eq!(native.len(), 20);
        let sha2 = scramble("caching_sha2_password", "secret", &nonce).unwrap();
        assert_eq!(sha2.len(), 32);
        assert!(scramble("dialog", "secret", &nonce).is_err());
        assert!(scramble("dialog", "", &nonce).unwrap().is_empty());
    }

    #[test]
    fn strange_packets_are_errors() {
        assert!(Reader(&[0xfc, 1]).length().is_err());
        assert_eq!(Reader(&[0xfb]).length(), Ok(None));
        assert_eq!(Reader(&[0xfc, 1, 2]).length(), Ok(Some(513)));
        assert_eq!(error(b"\xff\x01\x02#42000You cannot"), "You cannot");
        assert_eq!(error(b"\xff"), "");
    }
}
