//! Low-level text scanning helpers for CLI `--help` parsing (ANSI stripping, section headers,
//! column splitting, subcommand row extraction, and file I/O).

use std::collections::BTreeSet;
use std::path::Path;

use crate::error::UsageIdeCompletionsError;
use crate::help_args::PendingEntry;
use crate::help_parse::ParsedSubcommand;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HelpSection {
    Preamble,
    Usage,
    Commands,
    Arguments,
    Flags,
    GlobalFlags,
    /// Unclassified heading (such as GNU option categories) that may contain indented flag rows.
    Categorized,
    /// Non-spec sections (`Examples:`, `Environment:`, `Aliases:`, `Notes:`) ignored by the parser.
    Ignored,
}

pub(crate) fn read_help_file(path: &Path) -> Result<String, UsageIdeCompletionsError> {
    std::fs::read_to_string(path).map_err(|source| UsageIdeCompletionsError::HelpFileIo {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn infer_bin_from_help(help_text: &str) -> Option<String> {
    let clean = strip_ansi(help_text);
    let mut expect_next_line = false;
    for line in clean.lines() {
        let trimmed = line.trim();
        if expect_next_line {
            if trimmed.is_empty() {
                continue;
            }
            if let Some(first) = trimmed.split_whitespace().next()
                && is_valid_cmd_name(first)
            {
                return Some(first.to_owned());
            }
            expect_next_line = false;
        }
        if let Some(rest) = strip_prefix_ci(trimmed, "usage:") {
            let rest_trim = rest.trim();
            if rest_trim.is_empty() {
                expect_next_line = true;
            } else if let Some(first) = rest_trim.split_whitespace().next()
                && is_valid_cmd_name(first)
            {
                return Some(first.to_owned());
            }
        }
    }
    None
}

pub(crate) fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    let _ = chars.next();
                    for esc in chars.by_ref() {
                        if ('@'..='~').contains(&esc) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    let _ = chars.next();
                    for esc in chars.by_ref() {
                        if esc == '\x07' {
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn leading_spaces(line: &str) -> usize {
    line.chars()
        .take_while(|ch| *ch == ' ' || *ch == '\t')
        .map(|ch| if ch == '\t' { 4 } else { 1 })
        .sum()
}

pub(crate) fn is_footer_line(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    ((lower.starts_with("use \"") || lower.starts_with("run '") || lower.starts_with("see '"))
        && lower.contains("--help"))
        || lower.starts_with("report bugs to:")
        || lower.starts_with("gnu coreutils online help:")
        || lower.starts_with("full documentation")
}

pub(crate) fn detect_section_header(trimmed: &str, indent: usize) -> Option<(HelpSection, &str)> {
    if indent > 2 {
        return None;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "usage:") {
        return Some((HelpSection::Usage, rest.trim()));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.ends_with(':') || trimmed.starts_with('-') {
        return None;
    }
    let heading = lower.trim_end_matches(':').trim();
    let section = match heading {
        "commands"
        | "subcommands"
        | "available commands"
        | "core commands"
        | "management commands"
        | "additional commands"
        | "general commands"
        | "basic commands"
        | "advanced commands" => HelpSection::Commands,
        "arguments" | "positional arguments" | "args" => HelpSection::Arguments,
        "global flags" | "global options" | "persistent flags" | "inherited flags" => {
            HelpSection::GlobalFlags
        }
        "options" | "flags" | "optional arguments" | "common options" | "general options" => {
            HelpSection::Flags
        }
        "examples"
        | "example"
        | "environment"
        | "environment variables"
        | "env"
        | "aliases"
        | "notes"
        | "see also"
        | "learn more"
        | "additional help topics" => HelpSection::Ignored,
        other if other.ends_with(" commands") => HelpSection::Commands,
        other if other.ends_with(" flags") || other.ends_with(" options") => HelpSection::Flags,
        // GNU `--help` organizes flags under domain headings like `Miscellaneous:` or
        // `Pattern selection and interpretation:`.
        other if !other.is_empty() && other.len() <= 64 && !other.contains("  ") => {
            HelpSection::Categorized
        }
        _ => return None,
    };
    Some((section, ""))
}

pub(crate) fn looks_like_flag_line(trimmed: &str) -> bool {
    if let Some(rest) = trimmed.strip_prefix("--") {
        return rest
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphanumeric());
    }
    if let Some(rest) = trimmed.strip_prefix('-') {
        let mut chars = rest.chars();
        if let Some(first) = chars.next()
            && first.is_ascii_alphanumeric()
        {
            return matches!(
                chars.next(),
                None | Some(' ' | '\t' | ',' | '=' | '[' | '<')
            );
        }
    }
    false
}

pub(crate) fn is_argparse_subparser_group(trimmed: &str) -> bool {
    let head = split_columns(trimmed).map_or(trimmed, |(left, _)| left);
    head.starts_with('{') && head.ends_with('}') && head.contains(',')
}

pub(crate) fn looks_like_usage_continuation(trimmed: &str, cmd_name: &str) -> bool {
    let first = trimmed.split_whitespace().next().unwrap_or_default();
    first == cmd_name
        || trimmed.contains('[')
        || trimmed.contains('<')
        || trimmed.starts_with("or:")
}

pub(crate) fn split_columns(trimmed: &str) -> Option<(&str, &str)> {
    let bytes = trimmed.as_bytes();
    let mut depth_angle: usize = 0;
    let mut depth_bracket: usize = 0;
    let mut depth_brace: usize = 0;
    let mut idx = 0;

    while idx < bytes.len() {
        match bytes[idx] {
            b'<' => depth_angle = depth_angle.saturating_add(1),
            b'>' => depth_angle = depth_angle.saturating_sub(1),
            b'[' => depth_bracket = depth_bracket.saturating_add(1),
            b']' => depth_bracket = depth_bracket.saturating_sub(1),
            b'{' => depth_brace = depth_brace.saturating_add(1),
            b'}' => depth_brace = depth_brace.saturating_sub(1),
            b'\t' if depth_angle == 0 && depth_bracket == 0 && depth_brace == 0 => {
                let left = trimmed.get(..idx)?.trim_end();
                let right = trimmed.get(idx + 1..)?.trim();
                return (!left.is_empty()).then_some((left, right));
            }
            b' ' if depth_angle == 0
                && depth_bracket == 0
                && depth_brace == 0
                && bytes.get(idx + 1) == Some(&b' ') =>
            {
                let left = trimmed.get(..idx)?.trim_end();
                let right = trimmed.get(idx + 2..)?.trim();
                return (!left.is_empty()).then_some((left, right));
            }
            _ => {}
        }
        idx += 1;
    }
    None
}

pub(crate) fn append_desc(target: &mut String, extra: &str) {
    if extra.is_empty() {
        return;
    }
    if !target.is_empty() {
        target.push(' ');
    }
    target.push_str(extra);
}

pub(crate) fn build_subcommands(entries: &[PendingEntry]) -> Vec<ParsedSubcommand> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for entry in entries {
        let Some((name, mut aliases)) = parse_command_left(&entry.left) else {
            continue;
        };
        if !seen.insert(name.clone()) {
            continue;
        }
        let (clean_desc, desc_aliases) = extract_desc_aliases(&entry.desc);
        aliases.extend(desc_aliases);
        aliases.retain(|alias| alias != &name && is_valid_cmd_name(alias));
        let help = (!clean_desc.is_empty()).then_some(clean_desc);
        out.push(ParsedSubcommand {
            name,
            aliases,
            help,
        });
    }
    out
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        text.get(prefix.len()..)
    } else {
        None
    }
}

fn parse_command_left(left: &str) -> Option<(String, Vec<String>)> {
    let trimmed = left.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let mut aliases = Vec::new();
    let head = if let Some((before, after)) = trimmed.split_once('(') {
        if let Some(inside) = after.strip_suffix(')') {
            for alias in inside
                .split([',', ' '])
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                aliases.push(alias.to_owned());
            }
        }
        before.trim()
    } else {
        trimmed
    };

    let mut parts = head.split(',').map(str::trim).filter(|s| !s.is_empty());
    let primary = parts.next()?.split_whitespace().next()?;
    if !is_valid_cmd_name(primary) {
        return None;
    }
    for alias in parts {
        if let Some(tok) = alias.split_whitespace().next() {
            aliases.push(tok.to_owned());
        }
    }
    Some((primary.to_owned(), aliases))
}

fn extract_desc_aliases(desc: &str) -> (String, Vec<String>) {
    let mut aliases = Vec::new();
    let mut cleaned = desc.trim().to_owned();
    for marker in ["[aliases:", "[alias:"] {
        if let Some(start) = cleaned.to_ascii_lowercase().find(marker)
            && let Some(end_rel) = cleaned.get(start..).and_then(|s| s.find(']'))
        {
            let body_start = start + marker.len();
            let body_end = start + end_rel;
            if let Some(list) = cleaned.get(body_start..body_end) {
                for item in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    aliases.push(item.to_owned());
                }
            }
            let prefix = cleaned.get(..start).unwrap_or_default().trim_end();
            let suffix = cleaned.get(body_end + 1..).unwrap_or_default().trim_start();
            cleaned = if suffix.is_empty() {
                prefix.to_owned()
            } else if prefix.is_empty() {
                suffix.to_owned()
            } else {
                format!("{prefix} {suffix}")
            };
        }
    }
    (cleaned, aliases)
}

fn is_valid_cmd_name(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ':'))
}
