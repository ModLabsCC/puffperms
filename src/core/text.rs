//! Coloured text that is built like in LuckPerms and turned into JSON at the very end.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Black,
    DarkBlue,
    DarkGreen,
    DarkAqua,
    DarkRed,
    DarkPurple,
    Gold,
    Gray,
    DarkGray,
    Blue,
    Green,
    Aqua,
    Red,
    LightPurple,
    Yellow,
    White,
}

pub const DARK_GREEN: Color = Color::DarkGreen;
pub const DARK_AQUA: Color = Color::DarkAqua;
pub const DARK_RED: Color = Color::DarkRed;
pub const DARK_PURPLE: Color = Color::DarkPurple;
pub const GOLD: Color = Color::Gold;
pub const GRAY: Color = Color::Gray;
pub const DARK_GRAY: Color = Color::DarkGray;
pub const BLUE: Color = Color::Blue;
pub const GREEN: Color = Color::Green;
pub const AQUA: Color = Color::Aqua;
pub const RED: Color = Color::Red;
pub const YELLOW: Color = Color::Yellow;
pub const WHITE: Color = Color::White;

impl Color {
    fn name(self) -> &'static str {
        match self {
            Self::Black => "black",
            Self::DarkBlue => "dark_blue",
            Self::DarkGreen => "dark_green",
            Self::DarkAqua => "dark_aqua",
            Self::DarkRed => "dark_red",
            Self::DarkPurple => "dark_purple",
            Self::Gold => "gold",
            Self::Gray => "gray",
            Self::DarkGray => "dark_gray",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Aqua => "aqua",
            Self::Red => "red",
            Self::LightPurple => "light_purple",
            Self::Yellow => "yellow",
            Self::White => "white",
        }
    }

    fn from_code(code: char) -> Option<Self> {
        Some(match code.to_ascii_lowercase() {
            '0' => Self::Black,
            '1' => Self::DarkBlue,
            '2' => Self::DarkGreen,
            '3' => Self::DarkAqua,
            '4' => Self::DarkRed,
            '5' => Self::DarkPurple,
            '6' => Self::Gold,
            '7' => Self::Gray,
            '8' => Self::DarkGray,
            '9' => Self::Blue,
            'a' => Self::Green,
            'b' => Self::Aqua,
            'c' => Self::Red,
            'd' => Self::LightPurple,
            'e' => Self::Yellow,
            'f' => Self::White,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
enum Content {
    Plain(String),
    /// A line of the language file and what goes into its `{0}`, `{1}`, …
    Translated(String, Vec<Text>),
    /// `MiniMessage` that an admin wrote, for example in a prefix
    MiniMessage(String),
}

#[derive(Clone, Debug)]
enum Click {
    OpenUrl(String),
    RunCommand(String),
    SuggestCommand(String),
    Copy(String),
}

/// A piece of text with a colour, events and children
#[derive(Clone, Debug)]
pub struct Text {
    content: Content,
    color: Option<Value>,
    styles: Vec<(&'static str, bool)>,
    click: Option<Click>,
    hover: Option<Box<Self>>,
    children: Vec<Self>,
}

pub fn text(content: impl ToString) -> Text {
    Text {
        content: Content::Plain(content.to_string()),
        color: None,
        styles: Vec::new(),
        click: None,
        hover: None,
        children: Vec::new(),
    }
}

pub fn empty() -> Text {
    text("")
}

/// A line of the language file, without the `luckperms.` in front
pub fn tr(key: impl Into<String>) -> Text {
    Text {
        content: Content::Translated(key.into(), Vec::new()),
        ..empty()
    }
}

/// Several lines
pub fn lines(parts: impl IntoIterator<Item = Text>) -> Text {
    join(parts, "\n")
}

pub fn join(parts: impl IntoIterator<Item = Text>, separator: &str) -> Text {
    let mut out = empty();
    for (index, part) in parts.into_iter().enumerate() {
        if index > 0 {
            out.children.push(text(separator));
        }
        out.children.push(part);
    }
    out
}

/// Reads what an admin wrote in a prefix or suffix: `&` and `§` codes or `MiniMessage`
pub fn formatted_value(value: &str) -> Text {
    let mut out = if value.contains('&') || value.contains('§') {
        legacy(value)
    } else {
        Text {
            content: Content::MiniMessage(value.to_owned()),
            ..empty()
        }
    };
    out.hover = Some(Box::new(text(value).color(WHITE)));
    out
}

/// Reads `&` and `§` colour codes, also `&#rrggbb`
fn legacy(value: &str) -> Text {
    let mut out = empty();
    let mut current = empty();
    let mut buffer = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '&' && c != '§' {
            buffer.push(c);
            continue;
        }
        let Some(&code) = chars.peek() else {
            buffer.push(c);
            continue;
        };
        let hex: Option<String> = (code == '#').then(|| chars.clone().skip(1).take(6).collect());
        let color = if let Some(hex) = &hex
            && hex.len() == 6
            && hex.chars().all(|c| c.is_ascii_hexdigit())
        {
            Some(json!(format!("#{hex}")))
        } else {
            Color::from_code(code).map(|color| json!(color.name()))
        };
        let style = match code.to_ascii_lowercase() {
            'k' => Some("obfuscated"),
            'l' => Some("bold"),
            'm' => Some("strikethrough"),
            'n' => Some("underlined"),
            'o' => Some("italic"),
            _ => None,
        };
        if color.is_none() && style.is_none() && !code.eq_ignore_ascii_case(&'r') {
            buffer.push(c);
            continue;
        }
        chars.next();
        if color.is_some() && hex.is_some() {
            chars.by_ref().take(6).for_each(drop);
        }
        if !buffer.is_empty() {
            current.content = Content::Plain(std::mem::take(&mut buffer));
            out.children.push(current.clone());
        }
        if let Some(style) = style {
            current.styles.push((style, true));
        } else {
            current = empty();
            current.color = color;
        }
    }
    if !buffer.is_empty() {
        current.content = Content::Plain(buffer);
        out.children.push(current);
    }
    out
}

impl Text {
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(json!(color.name()));
        self
    }

    #[must_use]
    pub fn bold(mut self) -> Self {
        self.styles.push(("bold", true));
        self
    }

    #[must_use]
    pub fn append(mut self, child: impl Into<Self>) -> Self {
        self.children.push(child.into());
        self
    }

    #[must_use]
    pub fn append_if(self, condition: bool, child: impl FnOnce() -> Self) -> Self {
        if condition {
            self.append(child())
        } else {
            self
        }
    }

    #[must_use]
    pub fn args(mut self, args: impl IntoIterator<Item = Self>) -> Self {
        if let Content::Translated(_, slots) = &mut self.content {
            slots.extend(args);
        }
        self
    }

    #[must_use]
    pub fn open_url(mut self, url: impl ToString) -> Self {
        self.click = Some(Click::OpenUrl(url.to_string()));
        self
    }

    #[must_use]
    pub fn run_command(mut self, command: impl ToString) -> Self {
        self.click = Some(Click::RunCommand(command.to_string()));
        self
    }

    #[must_use]
    pub fn suggest_command(mut self, command: impl ToString) -> Self {
        self.click = Some(Click::SuggestCommand(command.to_string()));
        self
    }

    #[must_use]
    pub fn copy(mut self, value: impl ToString) -> Self {
        self.click = Some(Click::Copy(value.to_string()));
        self
    }

    #[must_use]
    pub fn hover(mut self, hover: Self) -> Self {
        self.hover = Some(Box::new(hover));
        self
    }

    /// The text without colours
    pub fn plain(&self, locale: &str) -> String {
        let mut out = String::new();
        self.write_plain(locale, &mut out);
        out
    }

    fn write_plain(&self, locale: &str, out: &mut String) {
        match &self.content {
            Content::Plain(text) => out.push_str(text),
            Content::MiniMessage(text) => out.push_str(&strip_tags(text)),
            Content::Translated(key, args) => {
                for part in split_pattern(&lookup(locale, key)) {
                    match part {
                        Part::Text(text) => out.push_str(&text),
                        Part::Slot(slot) => {
                            if let Some(arg) = args.get(slot) {
                                arg.write_plain(locale, out);
                            }
                        }
                    }
                }
            }
        }
        for child in &self.children {
            child.write_plain(locale, out);
        }
    }

    /// The text as Minecraft's own JSON.
    ///
    /// `mini` turns `MiniMessage` into JSON, which only the server can do
    pub fn to_json(&self, locale: &str, mini: &dyn Fn(&str) -> Value) -> Value {
        let mut map = Map::new();
        let mut extra: Vec<Value> = Vec::new();
        let mut own = String::new();
        match &self.content {
            Content::Plain(text) => own.clone_from(text),
            Content::MiniMessage(text) => extra.push(mini(text)),
            Content::Translated(key, args) => {
                for part in split_pattern(&lookup(locale, key)) {
                    match part {
                        Part::Text(text) => extra.push(json!({ "text": text })),
                        Part::Slot(slot) => {
                            if let Some(arg) = args.get(slot) {
                                extra.push(arg.to_json(locale, mini));
                            }
                        }
                    }
                }
            }
        }
        map.insert("text".into(), Value::String(own));
        if let Some(color) = &self.color {
            map.insert("color".into(), color.clone());
        }
        for (style, on) in &self.styles {
            map.insert((*style).into(), Value::Bool(*on));
        }
        if let Some(click) = &self.click {
            let click = match click {
                Click::OpenUrl(url) => json!({ "action": "open_url", "url": url }),
                Click::RunCommand(command) => {
                    json!({ "action": "run_command", "command": command })
                }
                Click::SuggestCommand(command) => {
                    json!({ "action": "suggest_command", "command": command })
                }
                Click::Copy(value) => json!({ "action": "copy_to_clipboard", "value": value }),
            };
            map.insert("click_event".into(), click);
        }
        if let Some(hover) = &self.hover {
            map.insert(
                "hover_event".into(),
                json!({ "action": "show_text", "value": hover.to_json(locale, mini) }),
            );
        }
        extra.extend(
            self.children
                .iter()
                .map(|child| child.to_json(locale, mini)),
        );
        if !extra.is_empty() {
            map.insert("extra".into(), Value::Array(extra));
        }
        Value::Object(map)
    }
}

fn strip_tags(input: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in input.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

enum Part {
    Text(String),
    Slot(usize),
}

/// Splits a line of the language file at its `{0}`, `{1}`, … and turns `''` into `'`
fn split_pattern(pattern: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut buffer = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' if chars.peek() == Some(&'\'') => {
                chars.next();
                buffer.push('\'');
            }
            '{' => {
                let slot: String = chars.by_ref().take_while(|&c| c != '}').collect();
                if let Ok(slot) = slot.parse() {
                    if !buffer.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut buffer)));
                    }
                    parts.push(Part::Slot(slot));
                }
            }
            _ => buffer.push(c),
        }
    }
    if !buffer.is_empty() {
        parts.push(Part::Text(buffer));
    }
    parts
}

type Language = HashMap<String, String>;

static ENGLISH: LazyLock<Language> =
    LazyLock::new(|| parse_properties(include_str!("../lang/en.properties")));

/// Further languages, by a tag such as `de` or `pt_br`
static LANGUAGES: LazyLock<RwLock<HashMap<String, Language>>> = LazyLock::new(RwLock::default);

/// Reads a `.properties` file
pub fn parse_properties(input: &str) -> Language {
    let mut out = HashMap::new();
    for line in input.lines() {
        let line = line.trim_start();
        if line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            out.insert(key.trim().to_owned(), unescape(value.trim_start()));
        }
    }
    out
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('u') => {
                let code: String = chars.by_ref().take(4).collect();
                if let Some(c) = u32::from_str_radix(&code, 16).ok().and_then(char::from_u32) {
                    out.push(c);
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

pub fn set_languages(languages: HashMap<String, Language>) {
    if let Ok(mut current) = LANGUAGES.write() {
        *current = languages;
    }
}

pub fn installed_languages() -> Vec<String> {
    let mut out: Vec<String> = LANGUAGES
        .read()
        .map(|languages| languages.keys().cloned().collect())
        .unwrap_or_default();
    out.sort();
    out
}

fn lookup(locale: &str, key: &str) -> String {
    let full = format!("luckperms.{key}");
    let locale = locale.to_lowercase().replace('-', "_");
    if let Ok(languages) = LANGUAGES.read() {
        let short = locale.split('_').next().unwrap_or_default();
        for tag in [locale.as_str(), short] {
            if let Some(line) = languages.get(tag).and_then(|language| language.get(&full)) {
                return line.clone();
            }
        }
    }
    ENGLISH.get(&full).cloned().unwrap_or(full)
}

/// Whether the English language file has this line
pub fn has_key(key: &str) -> bool {
    ENGLISH.contains_key(&format!("luckperms.{key}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_the_language_file_take_arguments() {
        let line = tr("command.misc.loading.error.user-not-found").args([text("Bob")]);
        assert_eq!(line.plain("en"), "A user for Bob could not be found");
        assert_eq!(
            tr("first-time.wiki-prompt").args([text("x")]).plain("en"),
            "Don't know where to start? Check here: x"
        );
    }

    #[test]
    fn colour_codes_become_children() {
        let json = legacy("&c[&lAdmin&r] &#00ff00x & y").to_json("en", &|_| Value::Null);
        let extra = json["extra"].as_array().unwrap();
        assert_eq!(extra[0]["color"], "red");
        assert_eq!(extra[1]["bold"], true);
        assert_eq!(extra[1]["text"], "Admin");
        assert_eq!(extra[2]["text"], "] ");
        assert_eq!(extra[3]["color"], "#00ff00");
        assert_eq!(extra[3]["text"], "x & y");
    }
}
