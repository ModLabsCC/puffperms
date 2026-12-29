//! The part of BSON that puffperms needs to talk to MongoDB. See <https://bsonspec.org/spec.html>

use crate::net::Result;

/// How deep documents can be inside of each other
const DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Bson {
    Double(f64),
    Text(String),
    Doc(Doc),
    List(Vec<Bson>),
    /// A type and the bytes
    Binary(u8, Vec<u8>),
    ObjectId([u8; 12]),
    Bool(bool),
    Date(i64),
    Null,
    Int32(i32),
    Int64(i64),
    /// Something puffperms has no use for, as its type and bytes
    Other(u8, Vec<u8>),
}

/// A document. The order of the fields matters
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc(pub Vec<(String, Bson)>);

impl From<&str> for Bson {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Bson {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<bool> for Bson {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i32> for Bson {
    fn from(number: i32) -> Self {
        Self::Int32(number)
    }
}

impl From<i64> for Bson {
    fn from(number: i64) -> Self {
        Self::Int64(number)
    }
}

impl From<Doc> for Bson {
    fn from(doc: Doc) -> Self {
        Self::Doc(doc)
    }
}

impl From<Vec<Self>> for Bson {
    fn from(list: Vec<Self>) -> Self {
        Self::List(list)
    }
}

/// `bson! { "key" => value }`
macro_rules! bson {
    ($($key:expr => $value:expr),* $(,)?) => {
        $crate::storage::bson::Doc(vec![$(($key.to_string(), $value.into())),*])
    };
}
pub(crate) use bson;

impl Bson {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_doc(&self) -> Option<&Doc> {
        match self {
            Self::Doc(doc) => Some(doc),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Self]> {
        match self {
            Self::List(list) => Some(list),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<i64> {
        match self {
            Self::Int32(number) => Some(i64::from(*number)),
            Self::Int64(number) => Some(*number),
            #[expect(clippy::cast_possible_truncation, reason = "these are whole numbers")]
            Self::Double(number) => Some(*number as i64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            other => other.as_number().map(|number| number != 0),
        }
    }

    /// Java wrote UUIDs in its own order for a long time, and LuckPerms still does
    pub fn uuid(id: &str) -> Self {
        let mut bytes = uuid_bytes(id);
        bytes[..8].reverse();
        bytes[8..].reverse();
        Self::Binary(3, bytes.to_vec())
    }

    pub fn standard_uuid(id: &str) -> Self {
        Self::Binary(4, uuid_bytes(id).to_vec())
    }

    pub fn as_uuid(&self) -> Option<String> {
        match self {
            Self::Text(text) => crate::core::random::parse_uuid(text),
            Self::Binary(kind @ (3 | 4), bytes) if bytes.len() == 16 => {
                let mut bytes = bytes.clone();
                if *kind == 3 {
                    bytes[..8].reverse();
                    bytes[8..].reverse();
                }
                crate::core::random::parse_uuid(&crate::core::random::hex(&bytes))
            }
            _ => None,
        }
    }

    fn kind(&self) -> u8 {
        match self {
            Self::Double(_) => 0x01,
            Self::Text(_) => 0x02,
            Self::Doc(_) => 0x03,
            Self::List(_) => 0x04,
            Self::Binary(..) => 0x05,
            Self::ObjectId(_) => 0x07,
            Self::Bool(_) => 0x08,
            Self::Date(_) => 0x09,
            Self::Null => 0x0a,
            Self::Int32(_) => 0x10,
            Self::Int64(_) => 0x12,
            Self::Other(kind, _) => *kind,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Double(number) => out.extend(number.to_le_bytes()),
            Self::Text(text) => {
                write_length(out, text.len() + 1);
                out.extend(text.as_bytes());
                out.push(0);
            }
            Self::Doc(doc) => doc.write(out),
            Self::List(list) => {
                write_fields(
                    out,
                    list.iter()
                        .enumerate()
                        .map(|(at, value)| (at.to_string(), value)),
                );
            }
            Self::Binary(kind, bytes) => {
                write_length(out, bytes.len());
                out.push(*kind);
                out.extend(bytes);
            }
            Self::ObjectId(id) => out.extend(id),
            Self::Bool(value) => out.push(u8::from(*value)),
            Self::Null => {}
            Self::Int32(number) => out.extend(number.to_le_bytes()),
            Self::Date(number) | Self::Int64(number) => out.extend(number.to_le_bytes()),
            Self::Other(_, bytes) => out.extend(bytes),
        }
    }
}

fn uuid_bytes(id: &str) -> [u8; 16] {
    let digits: Vec<u8> = id
        .chars()
        .filter_map(|c| c.to_digit(16))
        .filter_map(|digit| u8::try_from(digit).ok())
        .collect();
    let mut out = [0; 16];
    for (byte, pair) in out.iter_mut().zip(digits.chunks_exact(2)) {
        *byte = pair[0] << 4 | pair[1];
    }
    out
}

fn write_length(out: &mut Vec<u8>, length: usize) {
    // MongoDB takes 48 MB at most, so this always fits
    out.extend(i32::try_from(length).unwrap_or(i32::MAX).to_le_bytes());
}

fn write_fields<'a>(out: &mut Vec<u8>, fields: impl Iterator<Item = (String, &'a Bson)>) {
    let start = out.len();
    out.extend([0; 4]);
    for (key, value) in fields {
        out.push(value.kind());
        // A zero would end the key
        out.extend(key.bytes().filter(|&byte| byte != 0));
        out.push(0);
        value.write(out);
    }
    out.push(0);
    let length = i32::try_from(out.len() - start).unwrap_or(i32::MAX);
    out[start..start + 4].copy_from_slice(&length.to_le_bytes());
}

impl Doc {
    pub fn get(&self, key: &str) -> Option<&Bson> {
        self.0
            .iter()
            .find(|(other, _)| other == key)
            .map(|(_, value)| value)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_text()
    }

    pub fn number(&self, key: &str) -> Option<i64> {
        self.get(key)?.as_number()
    }

    pub fn doc(&self, key: &str) -> Option<&Self> {
        self.get(key)?.as_doc()
    }

    pub fn list(&self, key: &str) -> &[Bson] {
        self.get(key).and_then(Bson::as_list).unwrap_or_default()
    }

    pub fn push(&mut self, key: &str, value: impl Into<Bson>) {
        self.0.push((key.to_owned(), value.into()));
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        write_fields(out, self.0.iter().map(|(key, value)| (key.clone(), value)));
    }

    /// Reads a document that fills all the bytes
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader(bytes);
        reader
            .doc(0)
            .filter(|_| reader.0.is_empty())
            .ok_or_else(|| "MongoDB sent something that puffperms does not understand".into())
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn length(&mut self) -> Option<usize> {
        usize::try_from(i32::from_le_bytes(self.bytes()?)).ok()
    }

    fn key(&mut self) -> Option<String> {
        let end = self.0.iter().position(|&byte| byte == 0)?;
        let key = String::from_utf8_lossy(self.take(end)?).into_owned();
        self.take(1)?;
        Some(key)
    }

    fn doc(&mut self, depth: usize) -> Option<Doc> {
        if depth > DEPTH {
            return None;
        }
        let length = self.length()?.checked_sub(4)?;
        let mut inside = Reader(self.take(length)?);
        let mut fields = Vec::new();
        loop {
            let kind = inside.take(1)?[0];
            if kind == 0 {
                return inside.0.is_empty().then_some(Doc(fields));
            }
            fields.push((inside.key()?, inside.value(kind, depth)?));
        }
    }

    fn value(&mut self, kind: u8, depth: usize) -> Option<Bson> {
        Some(match kind {
            0x01 => Bson::Double(f64::from_le_bytes(self.bytes()?)),
            0x02 => {
                let length = self.length()?;
                let text = self.take(length)?.split_last()?.1;
                Bson::Text(String::from_utf8_lossy(text).into_owned())
            }
            0x03 => Bson::Doc(self.doc(depth + 1)?),
            0x04 => {
                let fields = self.doc(depth + 1)?.0;
                Bson::List(fields.into_iter().map(|(_, value)| value).collect())
            }
            0x05 => {
                let length = self.length()?;
                let kind = self.take(1)?[0];
                Bson::Binary(kind, self.take(length)?.to_vec())
            }
            0x07 => Bson::ObjectId(self.bytes()?),
            0x08 => Bson::Bool(self.take(1)?[0] != 0),
            0x09 => Bson::Date(i64::from_le_bytes(self.bytes()?)),
            0x0a => Bson::Null,
            0x10 => Bson::Int32(i32::from_le_bytes(self.bytes()?)),
            0x12 => Bson::Int64(i64::from_le_bytes(self.bytes()?)),
            // Timestamps and decimals
            0x11 => Bson::Other(kind, self.take(8)?.to_vec()),
            0x13 => Bson::Other(kind, self.take(16)?.to_vec()),
            0x06 | 0x7f | 0xff => Bson::Other(kind, Vec::new()),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_survive() {
        let doc = bson! {
            "a" => 1, "b" => 5_i64, "c" => "text ☃", "d" => true,
            "e" => vec![Bson::Null, Bson::Double(1.5)],
            "f" => bson! { "g" => Bson::ObjectId([1; 12]), "h" => Bson::Date(5) },
            "i" => Bson::uuid("c1d60c50-70b5-4722-8057-87767557e50d"),
            "j" => Bson::Other(0x11, vec![0; 8]),
        };
        let mut bytes = Vec::new();
        doc.write(&mut bytes);
        assert_eq!(Doc::parse(&bytes), Ok(doc));
        for end in 0..bytes.len() {
            assert!(Doc::parse(&bytes[..end]).is_err());
        }
        // The example of the specification
        let mut bytes = Vec::new();
        bson! { "hello" => "world" }.write(&mut bytes);
        assert_eq!(bytes, b"\x16\0\0\0\x02hello\0\x06\0\0\0world\0\0");
    }

    #[test]
    fn uuids_have_the_order_of_java() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        let Bson::Binary(3, bytes) = Bson::uuid(id) else {
            panic!()
        };
        assert_eq!(bytes[..3], [0x77, 0x66, 0x55]);
        assert_eq!(bytes[8..11], [0xff, 0xee, 0xdd]);
        assert_eq!(Bson::uuid(id).as_uuid().as_deref(), Some(id));
        assert_eq!(Bson::standard_uuid(id).as_uuid().as_deref(), Some(id));
        assert_eq!(Bson::from(id).as_uuid().as_deref(), Some(id));
    }
}
