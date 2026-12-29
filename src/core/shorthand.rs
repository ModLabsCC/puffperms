//! Expands `some.{a,b}.perm`, `some.(a|b)` and `some.{1-5}` into every permission it stands for.

use std::collections::BTreeSet;

const MAX_RESULTS: usize = 1000;
const MAX_RANGE: i64 = 250;

/// Every permission that `input` stands for, without `input` itself
pub fn expand(input: &str) -> Result<BTreeSet<String>, String> {
    let mut results = BTreeSet::from([input.to_owned()]);
    loop {
        let mut next = BTreeSet::new();
        let mut work = false;
        for entry in &results {
            if let Some(expanded) = expand_group(entry)? {
                work = true;
                next.extend(expanded);
            } else {
                next.insert(entry.clone());
            }
            if next.len() > MAX_RESULTS {
                return Err(format!(
                    "Results exceeded limit of {MAX_RESULTS} when parsing '{entry}'"
                ));
            }
        }
        results = next;
        if !work {
            break;
        }
    }
    results.remove(input);
    Ok(results)
}

fn either(input: &str, first: char, second: char) -> Option<usize> {
    input.find(first).or_else(|| input.find(second))
}

fn expand_group(input: &str) -> Result<Option<Vec<String>>, String> {
    let Some(open) = either(input, '{', '(') else {
        return Ok(None);
    };
    let Some(close) = either(input, '}', ')').filter(|&close| close > open) else {
        return Ok(None);
    };
    let (before, between, after) = (&input[..open], &input[open + 1..close], &input[close + 1..]);
    let values = if let Some(range) = number_range(between)? {
        range
    } else if let Some(range) = letter_range(between)? {
        range
    } else if between.contains([',', '|']) {
        between
            .split([',', '|'])
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        vec![between.to_owned()]
    };
    Ok(Some(
        values
            .into_iter()
            .map(|value| format!("{before}{value}{after}"))
            .collect(),
    ))
}

fn number_range(input: &str) -> Result<Option<Vec<String>>, String> {
    let Some((a, b)) = input.split_once('-') else {
        return Ok(None);
    };
    let (Ok(a), Ok(b)) = (a.parse::<i32>(), b.parse::<i32>()) else {
        return Ok(None);
    };
    let (low, high) = (i64::from(a.min(b)), i64::from(a.max(b)));
    if high - low > MAX_RANGE {
        return Err(format!(
            "Range between {a} and {b} exceeds limit of {MAX_RANGE}"
        ));
    }
    Ok(Some((low..=high).map(|n| n.to_string()).collect()))
}

fn letter_range(input: &str) -> Result<Option<Vec<String>>, String> {
    let chars: Vec<char> = input.chars().collect();
    let [a, '-', b] = chars[..] else {
        return Ok(None);
    };
    let (low, high) = (a.min(b), a.max(b));
    if i64::from(u32::from(high)) - i64::from(u32::from(low)) > MAX_RANGE {
        return Err(format!(
            "Range between {a} and {b} exceeds limit of {MAX_RANGE}"
        ));
    }
    Ok(Some((low..=high).map(String::from).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expanded(input: &str) -> Vec<String> {
        expand(input).unwrap().into_iter().collect()
    }

    #[test]
    fn groups_ranges_and_lists_expand() {
        assert_eq!(expanded("a.{b,c}.d"), ["a.b.d", "a.c.d"]);
        assert_eq!(expanded("a.(b|c)"), ["a.b", "a.c"]);
        assert_eq!(expanded("a.{1-3}"), ["a.1", "a.2", "a.3"]);
        assert_eq!(expanded("a.{x-z}"), ["a.x", "a.y", "a.z"]);
        assert_eq!(expanded("{a,b}.{c,d}"), ["a.c", "a.d", "b.c", "b.d"]);
        assert!(expanded("a.b.c").is_empty());
        assert!(expand("a.{1-9999}").is_err());
        assert!(expand("{1-200}.{1-200}").is_err());
    }
}
