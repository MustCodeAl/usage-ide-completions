//! Flag and option parser for CLI `--help` output (`clap`, `cobra`, `click`, `argparse`, `usage`, GNU).

use std::collections::BTreeSet;

use usage::{SpecArgBuilder, SpecFlag, SpecFlagBuilder};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlagScopeKind {
    Local,
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueRequirement {
    Required,
    Optional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RepeatMode {
    Once,
    Repeatable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlagNecessity {
    Optional,
    Required,
}

pub(crate) struct PendingFlag {
    pub(crate) spec_text: String,
    pub(crate) desc: String,
    pub(crate) scope: FlagScopeKind,
    pub(crate) indent: usize,
}

struct FlagParseAcc {
    shorts: Vec<char>,
    longs: Vec<String>,
    value_name: Option<String>,
    value_req: ValueRequirement,
    repeat: RepeatMode,
    inline_choices: Vec<String>,
}

impl FlagParseAcc {
    const fn new() -> Self {
        Self {
            shorts: Vec::new(),
            longs: Vec::new(),
            value_name: None,
            value_req: ValueRequirement::Required,
            repeat: RepeatMode::Once,
            inline_choices: Vec::new(),
        }
    }
}

pub(crate) fn build_flags(entries: &[PendingFlag]) -> Vec<SpecFlag> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for entry in entries {
        let Some(flag) = parse_flag_entry(entry) else {
            continue;
        };
        let key = flag
            .long
            .first()
            .cloned()
            .or_else(|| flag.short.first().map(ToString::to_string))
            .unwrap_or_default();
        if !key.is_empty() && seen.insert(key) {
            out.push(flag);
        }
    }
    out
}

fn parse_flag_entry(entry: &PendingFlag) -> Option<SpecFlag> {
    let mut acc = FlagParseAcc::new();
    for clause in split_flag_clauses(&entry.spec_text) {
        let clause = clause.trim();
        if !clause.is_empty() {
            parse_flag_clause(clause, &mut acc);
        }
    }

    if acc.shorts.is_empty() && acc.longs.is_empty() {
        return None;
    }

    let (clean_desc, desc_default, desc_choices, necessity) = extract_flag_metadata(&entry.desc);
    let choices = if acc.inline_choices.is_empty() {
        desc_choices
    } else {
        acc.inline_choices
    };

    let mut builder = SpecFlagBuilder::new()
        .shorts(acc.shorts.iter().copied())
        .longs(acc.longs.iter().cloned())
        .global(entry.scope == FlagScopeKind::Global)
        .var(acc.repeat == RepeatMode::Repeatable);
    if !clean_desc.is_empty() {
        builder = builder.help(clean_desc);
    }
    if let Some(default_val) = desc_default {
        builder = builder.default_value(default_val);
    } else if necessity == FlagNecessity::Required {
        builder = builder.required(true);
    }
    if acc.value_req == ValueRequirement::Optional {
        builder = builder.value_optional(true);
    }

    if let Some(raw_val) = acc
        .value_name
        .or_else(|| (!choices.is_empty()).then(|| "value".to_owned()))
    {
        let arg_name = refine_flag_value_name(&raw_val, acc.longs.first().map(String::as_str));
        let mut arg_builder = SpecArgBuilder::new()
            .name(arg_name)
            .required(acc.value_req == ValueRequirement::Required);
        if !choices.is_empty() {
            arg_builder = arg_builder.choices(choices);
        }
        builder = builder.arg(arg_builder.build());
    }

    Some(builder.build())
}

fn split_flag_clauses(spec: &str) -> Vec<&str> {
    let mut clauses = Vec::new();
    let bytes = spec.as_bytes();
    let mut start = 0;
    let mut bracket: usize = 0;
    let mut brace: usize = 0;
    let mut angle: usize = 0;

    for (idx, &byte) in bytes.iter().enumerate() {
        match byte {
            b'[' => bracket = bracket.saturating_add(1),
            b']' => bracket = bracket.saturating_sub(1),
            b'{' => brace = brace.saturating_add(1),
            b'}' => brace = brace.saturating_sub(1),
            b'<' => angle = angle.saturating_add(1),
            b'>' => angle = angle.saturating_sub(1),
            b',' if bracket == 0 && brace == 0 && angle == 0 => {
                if let Some(part) = spec.get(start..idx) {
                    clauses.push(part);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    if let Some(tail) = spec.get(start..) {
        clauses.push(tail);
    }
    clauses
}

fn parse_flag_clause(clause: &str, acc: &mut FlagParseAcc) {
    let (flag_part, after_space) = match clause.split_once(char::is_whitespace) {
        Some((head, tail)) => (head.trim(), Some(tail.trim())),
        None => (clause.trim(), None),
    };

    let (flag_head, eq_val, eq_req) = split_flag_equals(flag_part);
    let flag_clean = match flag_head.strip_suffix("...") {
        Some(rest) => {
            acc.repeat = RepeatMode::Repeatable;
            rest
        }
        None => flag_head,
    };

    if let Some(long_raw) = flag_clean.strip_prefix("--") {
        if is_valid_ident(long_raw) && !acc.longs.iter().any(|item| item == long_raw) {
            acc.longs.push(long_raw.to_owned());
        }
    } else if let Some(short_raw) = flag_clean.strip_prefix('-') {
        let mut chars = short_raw.chars();
        if let Some(ch) = chars.next()
            && chars.next().is_none()
            && ch.is_ascii_alphanumeric()
            && !acc.shorts.contains(&ch)
        {
            acc.shorts.push(ch);
        }
    }

    if eq_req == ValueRequirement::Optional {
        acc.value_req = ValueRequirement::Optional;
    }
    if let Some(val_tok) = eq_val {
        consume_flag_value_token(val_tok, acc);
        return;
    }
    if let Some(rest) = after_space {
        // Space-separated short+long aliases (as in `usage` help) recurse as another flag clause.
        if rest.starts_with('-') {
            parse_flag_clause(rest, acc);
        } else if !rest.starts_with('/') {
            // Skip Click boolean negation tails like `--debug / --no-debug`.
            consume_flag_value_token(rest, acc);
        }
    }
}

fn split_flag_equals(token: &str) -> (&str, Option<&str>, ValueRequirement) {
    if let Some((head, rest)) = token.split_once("[=") {
        let val = rest.trim_end_matches(']');
        return (head, Some(val), ValueRequirement::Optional);
    }
    if let Some((head, rest)) = token.split_once('=') {
        return (head, Some(rest), ValueRequirement::Required);
    }
    (token, None, ValueRequirement::Required)
}

fn consume_flag_value_token(raw: &str, acc: &mut FlagParseAcc) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if inner.contains('|') {
            let parsed: Vec<String> = inner
                .split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect();
            if !parsed.is_empty() {
                acc.inline_choices = parsed;
                if acc.value_name.is_none() {
                    acc.value_name = Some("value".to_owned());
                }
            }
            return;
        }
        acc.value_req = ValueRequirement::Optional;
        let clean = inner.trim_start_matches('=').trim_end_matches("...");
        if let Some(name) = sanitize_value_name(clean) {
            acc.value_name = Some(name);
        }
        return;
    }
    if let Some(inner) = trimmed.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        let parsed: Vec<String> = inner
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if !parsed.is_empty() {
            acc.inline_choices = parsed;
            if acc.value_name.is_none() {
                acc.value_name = Some("value".to_owned());
            }
        }
        return;
    }
    if trimmed.ends_with("...") {
        acc.repeat = RepeatMode::Repeatable;
    }
    let clean = trimmed
        .trim_end_matches("...")
        .trim_matches(|c| matches!(c, '<' | '>'));
    if let Some(name) = sanitize_value_name(clean) {
        acc.value_name = Some(name);
    }
}

fn extract_flag_metadata(desc: &str) -> (String, Option<String>, Vec<String>, FlagNecessity) {
    let mut cleaned = desc.trim().to_owned();
    let mut default_val: Option<String> = None;
    let mut choices: Vec<String> = Vec::new();
    let mut necessity = FlagNecessity::Optional;

    if let Some((next, values)) = strip_bracket_tag(&cleaned, "[possible values:", ']') {
        cleaned = next;
        choices = values
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
    }
    if let Some((next, _)) = strip_bracket_tag(&cleaned, "[required", ']')
        .or_else(|| strip_bracket_tag(&cleaned, "(required", ')'))
    {
        cleaned = next;
        necessity = FlagNecessity::Required;
    }
    if let Some((next, val)) = strip_bracket_tag(&cleaned, "[default:", ']')
        .or_else(|| strip_bracket_tag(&cleaned, "(default:", ')'))
        .or_else(|| strip_bracket_tag(&cleaned, "(default is ", ')'))
        .or_else(|| strip_bracket_tag(&cleaned, "(default ", ')'))
    {
        cleaned = next;
        let unquoted = val.trim().trim_matches(|c| c == '"' || c == '\'');
        if !unquoted.is_empty() {
            default_val = Some(unquoted.to_owned());
        }
    }

    (cleaned.trim().to_owned(), default_val, choices, necessity)
}

fn strip_bracket_tag(text: &str, open_ci: &str, close: char) -> Option<(String, String)> {
    let lower = text.to_ascii_lowercase();
    let start = lower.find(open_ci)?;
    let end_rel = text.get(start..)?.find(close)?;
    let value = text
        .get(start + open_ci.len()..start + end_rel)?
        .trim()
        .to_owned();
    let prefix = text.get(..start).unwrap_or_default().trim_end();
    let suffix = text
        .get(start + end_rel + 1..)
        .unwrap_or_default()
        .trim_start();
    let combined = if suffix.is_empty() {
        prefix.to_owned()
    } else if prefix.is_empty() {
        suffix.to_owned()
    } else {
        format!("{prefix} {suffix}")
    };
    Some((combined, value))
}

fn refine_flag_value_name(raw: &str, long_flag: Option<&str>) -> String {
    let generic_type = matches!(
        raw.to_ascii_lowercase().as_str(),
        "value"
            | "string"
            | "strings"
            | "stringarray"
            | "stringslice"
            | "stringtostring"
            | "int"
            | "int32"
            | "int64"
            | "uint"
            | "uint32"
            | "uint64"
            | "float"
            | "float32"
            | "float64"
            | "duration"
    );
    if generic_type && let Some(long_name) = long_flag {
        return long_name.to_owned();
    }
    raw.to_owned()
}

pub(crate) fn sanitize_value_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('-') {
        None
    } else {
        Some(cleaned)
    }
}

pub(crate) fn is_valid_ident(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
}
