//! Positional argument and `Usage:` synopsis parsing for CLI `--help` output.

use usage::{SpecArg, SpecArgBuilder};

use crate::help_flags::{is_valid_ident, sanitize_value_name};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArgNecessity {
    Required,
    Optional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArgMultiplicity {
    Single,
    Variadic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UsagePosition {
    BeforeOptions,
    AfterOptions,
}

pub(crate) struct UsageArg {
    name: String,
    necessity: ArgNecessity,
    multiplicity: ArgMultiplicity,
    help: Option<String>,
}

pub(crate) struct PendingEntry {
    pub(crate) left: String,
    pub(crate) desc: String,
    pub(crate) indent: usize,
}

pub(crate) fn collect_usage_args(cmd_name: &str, usage_line: &str, out: &mut Vec<UsageArg>) {
    let tokens = tokenize_usage_line(usage_line);
    let mut position = UsagePosition::BeforeOptions;
    let mut skipped_prefix = false;

    for raw in tokens {
        let token = raw.as_str();
        if !skipped_prefix
            && (token == cmd_name
                || token.eq_ignore_ascii_case("or:")
                || (!token.starts_with('[') && !token.starts_with('<')))
        {
            skipped_prefix = true;
            continue;
        }
        if token == cmd_name && out.is_empty() {
            continue;
        }
        if is_usage_meta_token(token) {
            position = UsagePosition::AfterOptions;
            continue;
        }
        if let Some(arg) = parse_usage_arg_token(token, position)
            && !out
                .iter()
                .any(|existing| existing.name.eq_ignore_ascii_case(&arg.name))
        {
            out.push(arg);
        }
    }
}

pub(crate) fn merge_positional_args(
    mut from_usage: Vec<UsageArg>,
    entries: &[PendingEntry],
) -> Vec<SpecArg> {
    for entry in entries {
        let Some(parsed) = parse_arg_section_entry(entry) else {
            continue;
        };
        if let Some(existing) = from_usage
            .iter_mut()
            .find(|item| item.name.eq_ignore_ascii_case(&parsed.name))
        {
            if existing.help.is_none() {
                existing.help = parsed.help;
            }
        } else {
            from_usage.push(parsed);
        }
    }

    from_usage
        .into_iter()
        .map(|arg| {
            let mut builder = SpecArgBuilder::new()
                .name(arg.name)
                .required(arg.necessity == ArgNecessity::Required)
                .var(arg.multiplicity == ArgMultiplicity::Variadic);
            if let Some(help) = arg.help {
                builder = builder.help(help);
            }
            builder.build()
        })
        .collect()
}

fn tokenize_usage_line(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut bracket: usize = 0;
    let mut angle: usize = 0;

    for ch in line.chars() {
        match ch {
            '[' => {
                bracket = bracket.saturating_add(1);
                current.push(ch);
            }
            ']' => {
                bracket = bracket.saturating_sub(1);
                current.push(ch);
            }
            '<' => {
                angle = angle.saturating_add(1);
                current.push(ch);
            }
            '>' => {
                angle = angle.saturating_sub(1);
                current.push(ch);
            }
            c if c.is_whitespace() && bracket == 0 && angle == 0 => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            other => current.push(other),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn is_usage_meta_token(token: &str) -> bool {
    let stripped = token
        .trim_end_matches("...")
        .trim_matches(|c| matches!(c, '[' | ']' | '<' | '>'))
        .trim();
    if stripped.starts_with('-') {
        return true;
    }
    matches!(
        stripped.to_ascii_uppercase().as_str(),
        "OPTIONS"
            | "OPTION"
            | "FLAGS"
            | "FLAG"
            | "COMMAND"
            | "COMMANDS"
            | "SUBCOMMAND"
            | "ARGS"
            | "ARGUMENTS"
            | "GLOBAL OPTIONS"
            | "GLOBAL FLAGS"
            | "--"
    )
}

fn parse_usage_arg_token(token: &str, position: UsagePosition) -> Option<UsageArg> {
    let (body, trailing_var) = match token.strip_suffix("...") {
        Some(rest) => (rest, true),
        None => (token, false),
    };
    let (inner, necessity) =
        if let Some(s) = body.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
            (s, ArgNecessity::Required)
        } else if let Some(s) = body.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            (s, ArgNecessity::Optional)
        } else if is_upper_placeholder(body)
            || (position == UsagePosition::AfterOptions && is_valid_ident(body))
        {
            (body, ArgNecessity::Required)
        } else {
            return None;
        };

    let inner_trim = inner.trim();
    if inner_trim.starts_with('-') || inner_trim.contains('|') {
        return None;
    }
    let (raw_name, inner_var) = match inner_trim.strip_suffix("...") {
        Some(rest) => (rest.trim(), true),
        None => (inner_trim, false),
    };
    let name = sanitize_value_name(raw_name)?;
    let multiplicity = if trailing_var || inner_var {
        ArgMultiplicity::Variadic
    } else {
        ArgMultiplicity::Single
    };
    Some(UsageArg {
        name,
        necessity,
        multiplicity,
        help: None,
    })
}

fn parse_arg_section_entry(entry: &PendingEntry) -> Option<UsageArg> {
    let token = entry.left.split_whitespace().next()?;
    let (body, trailing_var) = match token.strip_suffix("...") {
        Some(rest) => (rest, true),
        None => (token, false),
    };
    let (inner, necessity) =
        if let Some(s) = body.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
            (s, ArgNecessity::Required)
        } else if let Some(s) = body.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            (s, ArgNecessity::Optional)
        } else {
            (body, ArgNecessity::Required)
        };
    let name = sanitize_value_name(inner.trim_end_matches("..."))?;
    let multiplicity = if trailing_var || inner.ends_with("...") {
        ArgMultiplicity::Variadic
    } else {
        ArgMultiplicity::Single
    };
    let help = (!entry.desc.trim().is_empty()).then(|| entry.desc.trim().to_owned());
    Some(UsageArg {
        name,
        necessity,
        multiplicity,
        help,
    })
}

fn is_upper_placeholder(token: &str) -> bool {
    token.len() >= 2
        && token.chars().any(|ch| ch.is_ascii_uppercase())
        && token
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || matches!(ch, '_' | '-'))
}
