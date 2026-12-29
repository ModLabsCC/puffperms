//! What somebody typed after `/lp`.

use crate::app::App;
use crate::core::config::Config;
use crate::core::context::ContextSet;
use crate::core::duration;
use crate::core::holder::TemporaryMerge;
use crate::core::node::MAX_NAME_LENGTH;
use crate::core::time;
use crate::messages as m;

use super::Stop;

pub fn is_quote(c: char) -> bool {
    matches!(c, '"' | '“' | '”')
}

/// Cuts a line at its spaces. Quotes keep words together. With `keep_end`, a space at the end
/// starts one more word, which is how tab completion knows where it is
pub fn split(input: &str, keep_end: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = input;
    while let Some(first) = rest.chars().next() {
        let (word, after) = if is_quote(first) {
            let inside = &rest[first.len_utf8()..];
            match inside.find(is_quote) {
                Some(end) => {
                    let quote = inside[end..].chars().next().map_or(1, char::len_utf8);
                    let after = &inside[end + quote..];
                    (&inside[..end], after.strip_prefix(' ').unwrap_or(after))
                }
                None => {
                    out.push(inside.to_owned());
                    return out;
                }
            }
        } else {
            rest.split_once(' ').unwrap_or((rest, ""))
        };
        out.push(word.to_owned());
        rest = after;
    }
    if keep_end && input.ends_with(' ') {
        out.push(String::new());
    }
    out
}

/// `/lp u NAME p` is the same as `/lp user NAME permission`. While somebody still types, the last
/// word stays as it is
pub fn replace_short(args: &mut [String], finished: bool) {
    let length = args.len();
    let mut replace = |at: usize, words: &[(&str, &str)]| {
        if length > at && (finished || length > at + 1) {
            let word = args[at].to_lowercase();
            if let Some((_, long)) = words.iter().find(|(short, _)| *short == word) {
                (*long).clone_into(&mut args[at]);
            }
        }
        args.get(at).map(|word| word.to_lowercase())
    };
    let main = replace(
        0,
        &[("u", "user"), ("g", "group"), ("t", "track"), ("i", "info")],
    );
    if !matches!(main.as_deref(), Some("user" | "group")) {
        return;
    }
    let what = replace(
        2,
        &[
            ("p", "permission"),
            ("perm", "permission"),
            ("g", "parent"),
            ("group", "parent"),
            ("m", "meta"),
            ("i", "info"),
            ("e", "editor"),
        ],
    );
    if matches!(what.as_deref(), Some("permission" | "parent" | "meta")) {
        replace(3, &[("i", "info")]);
    }
}

/// Names of groups and tracks
pub fn is_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_NAME_LENGTH && !name.contains(' ')
}

/// The arguments of one command
#[derive(Clone, Debug)]
pub struct Args(Vec<String>);

impl Args {
    pub fn new(args: &[String]) -> Self {
        Self(args.to_vec())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn find(&self, at: usize) -> Option<String> {
        self.0.get(at).map(|arg| arg.replace("{SPACE}", " "))
    }

    pub fn get(&self, at: usize) -> Result<String, Stop> {
        self.find(at).ok_or(Stop::Usage)
    }

    pub fn from(&self, at: usize) -> Vec<String> {
        self.0.get(at..).unwrap_or_default().to_vec()
    }

    pub fn push(&mut self, arg: &str) {
        self.0.push(arg.to_owned());
    }

    pub fn insert_first(&mut self, arg: &str) {
        self.0.insert(0, arg.to_owned());
    }

    pub fn remove_at(&mut self, at: usize) -> Option<String> {
        (at < self.0.len()).then(|| self.0.remove(at))
    }

    /// Takes a flag such as `--upload` away, and says whether it was there
    pub fn remove_flag(&mut self, flag: &str) -> bool {
        let at = self.0.iter().position(|arg| arg == flag);
        at.and_then(|at| self.remove_at(at)).is_some()
    }

    pub fn number(&self, at: usize) -> Option<i32> {
        self.0.get(at)?.parse().ok()
    }

    pub fn page(&self, at: usize) -> usize {
        self.number(at)
            .and_then(|page| usize::try_from(page).ok())
            .unwrap_or(1)
    }

    pub fn priority(&self, at: usize) -> Result<i32, Stop> {
        let arg = self.get(at)?;
        arg.parse()
            .map_err(|_| m::meta_invalid_priority(&arg).into())
    }

    /// The name of a group in lower case
    pub fn group_name(&self, at: usize) -> Result<String, Stop> {
        let name = self.get(at)?.to_lowercase();
        if is_name(&name) {
            Ok(name)
        } else {
            Err(Stop::Usage)
        }
    }

    /// Reads `true` or `false`. If there is none, puts `true` there, so that everything after it
    /// has the usual place
    pub fn bool_or_insert(&mut self, at: usize) -> bool {
        match self.0.get(at).map(|arg| arg.to_lowercase()).as_deref() {
            Some("true") => true,
            Some("false") => false,
            _ => {
                let at = at.min(self.0.len());
                self.0.insert(at, "true".to_owned());
                true
            }
        }
    }

    /// Seconds from now. Also takes a time in seconds since 1970
    fn seconds(input: &str) -> Result<Option<i64>, Stop> {
        let seconds = match input.parse::<i64>() {
            Ok(moment) => Some(moment.saturating_sub(time::now())),
            Err(_) => duration::parse(input),
        };
        match seconds {
            Some(seconds) if seconds < 0 => Err(m::past_date_error().into()),
            other => Ok(other),
        }
    }

    pub fn duration(&self, at: usize) -> Result<i64, Stop> {
        let arg = self.get(at)?;
        Self::seconds(&arg)?.ok_or_else(|| m::illegal_date_error(&arg).into())
    }

    /// Nothing if there is no duration at this place
    pub fn find_duration(&self, at: usize) -> Result<Option<i64>, Stop> {
        self.find(at).map_or(Ok(None), |arg| Self::seconds(&arg))
    }

    /// Takes `accumulate`, `replace` or `deny` away. Without it, the setting counts
    pub fn take_merge(&mut self, at: usize, config: &Config) -> TemporaryMerge {
        let word = self.0.get(at).map(|arg| arg.to_lowercase());
        let merge = match word.as_deref() {
            Some("accumulate") => TemporaryMerge::AddToExisting,
            Some("replace") => TemporaryMerge::ReplaceIfLonger,
            Some("deny" | "none") => TemporaryMerge::None,
            _ => return config.temporary_add_behaviour,
        };
        self.remove_at(at);
        merge
    }

    /// Reads `server=lobby world=nether`, or `lobby nether`
    pub fn contexts_or_empty(&self, at: usize) -> ContextSet {
        let mut out = ContextSet::default();
        for index in at..self.len() {
            let entry = self.find(index).unwrap_or_default();
            match entry.split_once('=') {
                Some((key, value)) => out.add(key, value),
                None if index == at + 1 => out.add("world", &entry),
                None => out.add("server", &entry),
            }
        }
        out
    }

    /// The same, but with the default ones of `contexts.json` if nothing is there
    pub fn contexts(&self, at: usize, app: &App) -> ContextSet {
        if self.len() <= at {
            app.default_contexts()
        } else {
            self.contexts_or_empty(at)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_luckperms() {
        assert_eq!(split("user  Bob info", false), ["user", "", "Bob", "info"]);
        assert_eq!(
            split("x “[Boss] &c” 5 \"a b\"c \"\"", false),
            ["x", "[Boss] &c", "5", "a b", "c", ""]
        );
        assert_eq!(split("user ", true), ["user", ""]);
        assert_eq!(split("user ", false), ["user"]);
        assert_eq!(split("open \"end", false), ["open", "end"]);
        assert!(split("", true).is_empty());
    }

    #[test]
    fn short_words() {
        let short = |line: &str, finished| {
            let mut args = split(line, true);
            replace_short(&mut args, finished);
            args.join(" ")
        };
        assert_eq!(short("u Bob p i", true), "user Bob permission info");
        assert_eq!(short("g admin g set x", true), "group admin parent set x");
        assert_eq!(short("u", false), "u");
        assert_eq!(short("u Bob p", false), "user Bob p");
        assert_eq!(short("t staff i", true), "track staff i");
    }

    #[test]
    fn arguments_are_read() {
        let mut args = Args::new(&split("node 1d replace lobby nether x=y", false));
        assert!(args.bool_or_insert(1));
        assert_eq!(args.duration(2).ok(), Some(86_400));
        let config = Config::default();
        assert_eq!(args.take_merge(3, &config), TemporaryMerge::ReplaceIfLonger);
        let contexts =
            ContextSet::from_iter([("server", "lobby"), ("world", "nether"), ("x", "y")]);
        assert_eq!(args.contexts_or_empty(3), contexts);
        assert!(Args::new(&["-5".into()]).duration(0).is_err());
        assert!(Args::new(&["soon".into()]).duration(0).is_err());
    }
}
