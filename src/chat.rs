//! Prefix and suffix in chat, if `chat-formatter` is on.

use crate::core::engine::MetaData;

/// Text that somebody else wrote, so that no part of it is a tag
pub fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('<', "\\<")
}

/// Turns `&c` and `§c` into `MiniMessage`. A prefix that has neither is `MiniMessage` already
pub fn to_mini_message(value: &str) -> String {
    if !value.contains(['&', '§']) {
        return value.to_owned();
    }
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find(['&', '§']) {
        let (before, sign) = rest.split_at(at);
        out += &escape(before);
        let after = &sign[sign.chars().next().map_or(0, char::len_utf8)..];
        let hex = after
            .strip_prefix('#')
            .and_then(|hex| hex.get(..6))
            .filter(|hex| hex.chars().all(|c| c.is_ascii_hexdigit()));
        if let Some(hex) = hex {
            out += &format!("<reset><#{hex}>");
            rest = &after[7..];
            continue;
        }
        let tag = after.chars().next().and_then(|code| {
            Some(match code.to_ascii_lowercase() {
                '0' => "<reset><black>",
                '1' => "<reset><dark_blue>",
                '2' => "<reset><dark_green>",
                '3' => "<reset><dark_aqua>",
                '4' => "<reset><dark_red>",
                '5' => "<reset><dark_purple>",
                '6' => "<reset><gold>",
                '7' => "<reset><gray>",
                '8' => "<reset><dark_gray>",
                '9' => "<reset><blue>",
                'a' => "<reset><green>",
                'b' => "<reset><aqua>",
                'c' => "<reset><red>",
                'd' => "<reset><light_purple>",
                'e' => "<reset><yellow>",
                'f' => "<reset><white>",
                'k' => "<obfuscated>",
                'l' => "<bold>",
                'm' => "<strikethrough>",
                'n' => "<underlined>",
                'o' => "<italic>",
                'r' => "<reset>",
                _ => return None,
            })
        });
        // All codes are one byte long
        rest = if let Some(tag) = tag {
            out += tag;
            &after[1..]
        } else {
            out.push('&');
            after
        };
    }
    out + &escape(rest)
}

/// The line for a chat message, as `MiniMessage`
pub fn format(template: &str, name: &str, meta: &MetaData, message: &str) -> String {
    let mut out = String::new();
    let mut rest = template;
    // Only the template is searched, so nobody can write <prefix> into the chat
    while let Some(at) = rest.find('<') {
        let (before, tag) = rest.split_at(at);
        out += before;
        let Some(end) = tag.find('>') else {
            rest = tag;
            break;
        };
        let value = |value: &Option<String>| to_mini_message(value.as_deref().unwrap_or_default());
        match &tag[1..end] {
            "prefix" => out += &value(&meta.prefix),
            "suffix" => out += &value(&meta.suffix),
            "name" => out += &escape(name),
            "group" => out += &escape(meta.primary_group.as_deref().unwrap_or_default()),
            "message" => out += &escape(message),
            _ => out += &tag[..=end],
        }
        rest = &tag[end + 1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes_become_tags() {
        assert_eq!(to_mini_message("<red>[A] "), "<red>[A] ");
        assert_eq!(to_mini_message("&c[A] §lB"), "<reset><red>[A] <bold>B");
        assert_eq!(
            to_mini_message("&#12abEF<x> R&Z"),
            "<reset><#12abEF>\\<x> R&Z"
        );
        assert_eq!(to_mini_message("Q&A &"), "Q<reset><green> &");
        assert_eq!(to_mini_message("&ü&#12"), "&ü&#12");
    }

    #[test]
    fn players_cannot_write_tags() {
        let meta = MetaData {
            prefix: Some("&c[Admin] ".into()),
            ..MetaData::default()
        };
        let line = format(
            "<prefix><name><suffix><reset>: <message>",
            "Bob",
            &meta,
            "<prefix> \\",
        );
        assert_eq!(line, "<reset><red>[Admin] Bob<reset>: \\<prefix> \\\\");
        assert_eq!(format("<b", "Bob", &meta, ""), "<b");
    }
}
