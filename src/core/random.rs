//! Random identifiers and keys.

pub fn bytes<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    // Without random numbers nothing that asks for them is safe, so stop here
    getrandom::fill(&mut out).expect("the server has no random numbers");
    out
}

/// A UUID with dashes
pub fn uuid() -> String {
    let mut bytes = bytes::<16>();
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    with_dashes(&hex(&bytes))
}

/// Short text of letters and digits that is easy to compare
pub fn code(length: usize) -> String {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut out = String::with_capacity(length);
    while out.len() < length {
        for byte in bytes::<16>() {
            // 252 is the last multiple of 36, so every letter is as likely as any other
            if byte < 252 && out.len() < length {
                out.push(char::from(LETTERS[usize::from(byte) % LETTERS.len()]));
            }
        }
    }
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn with_dashes(hex: &str) -> String {
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Reads a UUID with or without dashes, and gives it back with dashes
pub fn parse_uuid(input: &str) -> Option<String> {
    let hex: String = input
        .chars()
        .filter(|&c| c != '-')
        .collect::<String>()
        .to_lowercase();
    let dashes = input.len() - hex.len();
    (hex.len() == 32 && hex.is_ascii() && matches!(dashes, 0 | 4))
        .then(|| hex.chars().all(|c| c.is_ascii_hexdigit()))
        .filter(|&ok| ok)
        .map(|_| with_dashes(&hex))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_are_read_and_made() {
        let id = uuid();
        assert_eq!(parse_uuid(&id), Some(id.clone()));
        assert_eq!(parse_uuid(&id.replace('-', "")), Some(id));
        assert_eq!(parse_uuid("Notch"), None);
        assert_eq!(parse_uuid("é1d60c50-70b5-4722-8057-87767557e50"), None);
        assert_eq!(code(10).len(), 10);
    }
}
