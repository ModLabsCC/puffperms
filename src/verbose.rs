//! `/lp verbose`: shows and records which permissions the server asks for.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::app::{App, Sender};
use crate::core::context::ContextSet;
use crate::core::duration::duration_concise;
use crate::core::engine::{CheckResult, Tristate};
use crate::core::node::Node;
use crate::core::text::{Text, join};
use crate::core::time;
use crate::messages as m;
use crate::net::{sleep, spawn};

/// Who asked, in the words of LuckPerms
pub const PUFFKIN: &str = "PLATFORM_API_HAS_PERMISSION";
pub const PUFFPERMS: &str = "INTERNAL";
pub const PLUGIN: &str = "THIRD_PARTY_API";

const MAX_EVENTS: usize = 10_000;
/// Checks that wait until somebody looks at them
const MAX_WAITING: usize = 20_000;
const LOOK: Duration = Duration::from_millis(100);
/// At most so many lines each second
const LINES_PLAYER: usize = 50;
const LINES_CONSOLE: usize = 100;

pub enum What {
    Permission(String, CheckResult),
    /// A key, its value and the node behind it
    Meta(String, Option<String>, Option<Node>),
}

pub struct Event {
    pub origin: &'static str,
    pub id: String,
    pub name: String,
    pub contexts: ContextSet,
    pub time: u128,
    pub what: What,
}

/// The name that LuckPerms uses, so that the website finds the last part of it
fn class_of(processor: &str) -> String {
    format!("me.lucko.luckperms.{processor}")
}

impl Event {
    /// Whether a word of a filter fits
    fn is(&self, word: &str) -> bool {
        let starts = |name: &str| name.to_lowercase().starts_with(&word.to_lowercase());
        let same = |name: &str| name.eq_ignore_ascii_case(word);
        same(&self.name)
            || match &self.what {
                What::Permission(permission, result) => {
                    word == "permission" || starts(permission) || same(result.result.name())
                }
                What::Meta(key, value, _) => {
                    word == "meta" || starts(key) || same(value.as_deref().unwrap_or("null"))
                }
            }
    }

    fn line(&self) -> Text {
        match &self.what {
            What::Permission(permission, result) => {
                m::verbose_log_permission(&self.name, permission, result.result)
            }
            What::Meta(key, value, _) => {
                m::verbose_log_meta(&self.name, key, value.as_deref().unwrap_or("null"))
            }
        }
    }

    fn details(&self) -> Text {
        let (kind, processor, node) = match &self.what {
            What::Permission(_, result) => ("permission", result.processor, result.node.as_ref()),
            What::Meta(_, _, node) => ("meta", None, node.as_ref()),
        };
        let mut lines = vec![
            m::verbose_log_hover_type(kind),
            m::verbose_log_hover_origin(self.origin),
        ];
        lines.extend(processor.map(m::verbose_log_hover_processor));
        lines.extend(node.map(m::verbose_log_hover_cause));
        lines.push(m::verbose_log_hover_context(&self.contexts));
        join(lines, "\n")
    }

    fn to_json(&self) -> Value {
        let contexts: Vec<Value> = self
            .contexts
            .iter()
            .map(|(key, value)| json!({ "key": key, "value": value }))
            .collect();
        let mut out = json!({
            "type": "permission",
            "origin": self.origin.to_lowercase(),
            "who": { "identifier": self.name, "type": "user", "name": self.name, "uuid": self.id },
            "queryMode": "contextual",
            "context": contexts,
            "time": u64::try_from(self.time).unwrap_or_default(),
            "trace": ["Puffkin does not say which plugin asked"],
            "thread": "server",
        });
        let (result, processor, node) = match &self.what {
            What::Permission(permission, result) => {
                out["permission"] = permission.as_str().into();
                let name = result.result.name();
                out["result"] = name.into();
                if result.result == Tristate::Undefined && result.node.is_none() {
                    return out;
                }
                (name, result.processor, result.node.as_ref())
            }
            What::Meta(key, value, node) => {
                let value = value.as_deref().unwrap_or("null");
                out["type"] = "meta".into();
                out["key"] = key.as_str().into();
                out["result"] = value.into();
                (value, None, node.as_ref())
            }
        };
        // The website cannot do without a processor
        let processor = class_of(processor.unwrap_or("common.MetaAccumulator"));
        out["resultInfo"] = json!({ "result": result, "processorClass": processor });
        if let Some(node) = node {
            let mut json = node.to_json();
            if let Some(origin) = &node.origin {
                let origin = json!({ "type": origin.kind.name(), "name": origin.name });
                json["metadata"] = json!({ "inheritanceOrigin": origin });
            }
            out["resultInfo"]["node"] = json;
        }
        out
    }
}

// ---- Filters ----------------------------------------------------------------------------------------------

/// Such as `Bob & minecraft: & !(true | undefined)`
#[derive(Debug, PartialEq)]
enum Expression {
    Word(String),
    Not(Box<Self>),
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
}

#[derive(Debug, Default, PartialEq)]
pub struct Filter {
    text: String,
    expression: Option<Expression>,
}

const MAX_DEPTH: usize = 50;

struct Parser<'a> {
    rest: &'a str,
    depth: usize,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }

    /// Skips this character if it is the next one
    fn take(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        if found {
            self.rest = &self.rest[c.len_utf8()..];
        }
        found
    }

    fn any(&mut self) -> Result<Expression, String> {
        let mut out = self.all()?;
        while self.take('|') {
            out = Expression::Or(Box::new(out), Box::new(self.all()?));
        }
        Ok(out)
    }

    fn all(&mut self) -> Result<Expression, String> {
        let mut out = self.one()?;
        while self.take('&') {
            out = Expression::And(Box::new(out), Box::new(self.one()?));
        }
        Ok(out)
    }

    fn one(&mut self) -> Result<Expression, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("Malformed expression".to_owned());
        }
        let out = if self.take('!') {
            Expression::Not(Box::new(self.one()?))
        } else if self.take('(') {
            let inside = self.any()?;
            if !self.take(')') {
                return Err("Brackets are not matched".to_owned());
            }
            inside
        } else {
            let is_end = |c: char| c.is_whitespace() || "()&|!".contains(c);
            self.peek();
            let end = self.rest.find(is_end).unwrap_or(self.rest.len());
            if end == 0 {
                return Err("Malformed expression".to_owned());
            }
            let (word, rest) = self.rest.split_at(end);
            self.rest = rest;
            Expression::Word(word.to_owned())
        };
        self.depth -= 1;
        Ok(out)
    }
}

impl Expression {
    fn takes(&self, event: &Event) -> bool {
        match self {
            Self::Word(word) => event.is(word),
            Self::Not(inside) => !inside.takes(event),
            Self::And(a, b) => a.takes(event) && b.takes(event),
            Self::Or(a, b) => a.takes(event) || b.takes(event),
        }
    }
}

impl Filter {
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.is_empty() {
            return Ok(Self::default());
        }
        let mut parser = Parser {
            rest: text,
            depth: 0,
        };
        let expression = parser.any()?;
        if parser.peek().is_some() {
            return Err("Malformed expression".to_owned());
        }
        Ok(Self {
            text: text.to_owned(),
            expression: Some(expression),
        })
    }

    fn takes(&self, event: &Event) -> bool {
        self.expression.as_ref().is_none_or(|it| it.takes(event))
    }
}

// ---- Listeners --------------------------------------------------------------------------------------------

/// Somebody who records checks
pub struct Listener {
    sender: Sender,
    filter: Filter,
    notify: bool,
    since: i64,
    total: usize,
    pub matched: usize,
    events: Vec<Rc<Event>>,
    /// When the last lines were sent
    lines: VecDeque<u128>,
    warned: bool,
}

impl Listener {
    fn hear(&mut self, event: &Rc<Event>) {
        self.total += 1;
        if !self.filter.takes(event) {
            return;
        }
        self.matched += 1;
        if self.events.len() < MAX_EVENTS {
            self.events.push(event.clone());
        }
        if self.notify && self.may_say_more() {
            let line = event.line();
            self.sender.tell(if self.sender.is_console() {
                line
            } else {
                line.hover(event.details())
            });
        }
    }

    fn may_say_more(&mut self) -> bool {
        let now = time::millis();
        while self.lines.front().is_some_and(|&at| at + 1000 < now) {
            self.lines.pop_front();
        }
        let limit = if self.sender.is_console() {
            LINES_CONSOLE
        } else {
            LINES_PLAYER
        };
        if self.lines.len() >= limit {
            if !std::mem::replace(&mut self.warned, true) {
                self.sender.tell(m::verbose_notification_rate_limited());
            }
            return false;
        }
        self.lines.push_back(now);
        self.warned = false;
        true
    }

    /// What the website shows
    pub fn to_json(&self, app: &App) -> Value {
        let now = time::now();
        let filter = if self.filter.text.is_empty() {
            "any"
        } else {
            &self.filter.text
        };
        let events: Vec<Value> = self.events.iter().map(|event| event.to_json()).collect();
        json!({
            "metadata": {
                "startTime": time::for_web(self.since),
                "endTime": time::for_web(now),
                "duration": duration_concise(now - self.since).plain("en"),
                "count": { "matched": self.matched, "total": self.total },
                "uploader": app.uploader(&self.sender),
                "filter": filter,
                "truncated": self.matched > self.events.len(),
                "platform": "Puffkin",
            },
            "data": events,
        })
    }
}

#[derive(Default)]
pub struct Verbose {
    listeners: RefCell<HashMap<String, Listener>>,
    waiting: RefCell<Vec<Rc<Event>>>,
    on: Cell<bool>,
}

impl Verbose {
    pub fn is_on(&self) -> bool {
        self.on.get()
    }

    /// The server waits for the answer to a check, so listeners hear about it a bit later
    pub fn offer(&self, event: Event) {
        let mut waiting = self.waiting.borrow_mut();
        if self.on.get() && waiting.len() < MAX_WAITING {
            waiting.push(Rc::new(event));
        }
    }

    pub fn flush(&self) {
        let events = self.waiting.take();
        let mut listeners = self.listeners.borrow_mut();
        for event in &events {
            for listener in listeners.values_mut() {
                listener.hear(event);
            }
        }
    }

    pub fn start(app: &Rc<App>, sender: &Sender, filter: Filter, notify: bool) {
        let this = &app.verbose;
        this.flush();
        let listener = Listener {
            sender: sender.clone(),
            filter,
            notify,
            since: time::now(),
            total: 0,
            matched: 0,
            events: Vec::new(),
            lines: VecDeque::new(),
            warned: false,
        };
        let id = sender.id().to_owned();
        this.listeners.borrow_mut().insert(id, listener);
        if this.on.replace(true) {
            return;
        }
        let app = app.clone();
        spawn(async move {
            while app.verbose.on.get() {
                sleep(LOOK).await;
                let is_here = |listener: &Listener| {
                    listener.sender.is_console() || app.online(listener.sender.id()).is_some()
                };
                app.verbose.flush();
                let mut listeners = app.verbose.listeners.borrow_mut();
                listeners.retain(|_, listener| is_here(listener));
                app.verbose.on.set(!listeners.is_empty());
            }
        });
    }

    pub fn stop(&self, sender: &Sender) -> Option<Listener> {
        self.flush();
        self.listeners.borrow_mut().remove(sender.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_decide() {
        let event = Event {
            origin: PUFFKIN,
            id: String::new(),
            name: "Bob".into(),
            contexts: ContextSet::default(),
            time: 0,
            what: What::Permission(
                "minecraft:command.give".into(),
                CheckResult {
                    result: Tristate::True,
                    ..CheckResult::default()
                },
            ),
        };
        for (filter, wanted) in [
            ("", true),
            ("bob", true),
            ("eve", false),
            ("minecraft:", true),
            ("bob & true", true),
            ("bob&false", false),
            ("eve | permission", true),
            ("!eve", true),
            ("!(bob & (true | false))", false),
            ("eve | bob & true", true),
            ("eve & true | bob", true),
            ("undefined", false),
        ] {
            let filter = Filter::parse(filter).unwrap();
            assert_eq!(filter.takes(&event), wanted, "{}", filter.text);
        }
        for wrong in ["(", "a &", "(a | b", "a b", "&", ")", &"!".repeat(200)] {
            assert!(Filter::parse(wrong).is_err(), "{wrong}");
        }
    }
}
