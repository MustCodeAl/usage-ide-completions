//! Leaf string-escaping, indentation, and identifier normalization helpers shared by renderers.

use std::collections::BTreeSet;
use std::fmt::Write as _;

const SPACES: &str = "                                                                ";

/// Appends `count` ASCII space characters to `out` without intermediate allocations.
pub(crate) fn push_indent(out: &mut String, mut count: usize) {
    while count > 0 {
        let chunk = count.min(SPACES.len());
        out.push_str(&SPACES[..chunk]);
        count -= chunk;
    }
}

/// Appends a double-quoted JavaScript/TypeScript string literal to `out`.
pub(crate) fn write_js_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Appends a JavaScript/TypeScript array of string literals to `out`.
pub(crate) fn write_js_string_array<S: AsRef<str>>(out: &mut String, items: &[S]) {
    out.push('[');
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        write_js_string(out, item.as_ref());
    }
    out.push(']');
}

#[derive(Clone, Copy)]
enum UnicodeEscapeStyle {
    FourHex,
    BracedHex,
}

fn write_double_quoted_escaped(out: &mut String, value: &str, style: UnicodeEscapeStyle) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 || c == '\u{007f}' => match style {
                UnicodeEscapeStyle::FourHex => {
                    let _ = write!(out, "\\u{:04x}", u32::from(c));
                }
                UnicodeEscapeStyle::BracedHex => {
                    let _ = write!(out, "\\u{{{:04x}}}", u32::from(c));
                }
            },
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Appends a double-quoted YAML scalar string to `out`.
pub(crate) fn write_yaml_str(out: &mut String, value: &str) {
    write_double_quoted_escaped(out, value, UnicodeEscapeStyle::FourHex);
}

/// Appends a YAML mapping key, quoting values that could parse as YAML keywords or numbers.
pub(crate) fn write_yaml_key(out: &mut String, key: &str) {
    if is_safe_plain_yaml_key(key) {
        out.push_str(key);
    } else {
        write_yaml_str(out, key);
    }
}

fn is_safe_plain_yaml_key(key: &str) -> bool {
    let Some(first) = key.bytes().next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return false;
    }
    !matches!(
        key.to_ascii_lowercase().as_str(),
        "true" | "false" | "yes" | "no" | "on" | "off" | "null" | "y" | "n"
    )
}

/// Appends a double-quoted Nushell string literal to `out`.
pub(crate) fn write_nu_quote(out: &mut String, value: &str) {
    write_double_quoted_escaped(out, value, UnicodeEscapeStyle::BracedHex);
}

/// Appends a single-line comment body to `out`, flattening line breaks into spaces.
pub(crate) fn write_flat_comment(out: &mut String, raw: &str) {
    let mut prev_break = false;
    for ch in raw.chars() {
        if ch == '\r' || ch == '\n' {
            if !prev_break {
                out.push(' ');
                prev_break = true;
            }
        } else {
            out.push(ch);
            prev_break = false;
        }
    }
}

/// Normalizes an arbitrary CLI name into a lowercase ASCII `snake_case` identifier.
///
/// Falls back to `"arg"` when no ASCII alphanumeric characters are present and prefixes
/// leading digits with `"arg_"` so the result is valid in Nushell and Warp templates.
#[must_use]
pub(crate) fn sanitize_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        return "arg".to_owned();
    }
    if trimmed.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        format!("arg_{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

/// Normalizes `raw` via [`sanitize_ident`] and appends `_2`, `_3`, ... until unique in `used`.
#[must_use]
pub(crate) fn unique_ident(raw: &str, used: &mut BTreeSet<String>) -> String {
    let base = sanitize_ident(raw);
    if used.insert(base.clone()) {
        return base;
    }
    let mut idx = 2_u32;
    loop {
        let candidate = format!("{base}_{idx}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        idx = idx.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        push_indent, sanitize_ident, write_flat_comment, write_js_string, write_nu_quote,
        write_yaml_key, write_yaml_str,
    };

    #[test]
    fn indent_handles_small_and_large_widths() {
        let mut out = String::new();
        push_indent(&mut out, 0);
        assert!(out.is_empty(), "zero indent should push nothing");
        push_indent(&mut out, 100);
        assert_eq!(out.len(), 100, "indent width must match requested length");
        assert!(out.bytes().all(|b| b == b' '), "indent must be spaces only");
    }

    #[test]
    fn yaml_key_quotes_reserved_scalars_and_numeric_keys() {
        for reserved in [
            "true", "False", "YES", "no", "on", "off", "null", "123", "-v", "",
        ] {
            let mut out = String::new();
            write_yaml_key(&mut out, reserved);
            assert!(
                out.starts_with('"') && out.ends_with('"'),
                "key {reserved:?} must be quoted, got {out}"
            );
        }
        let mut plain = String::new();
        write_yaml_key(&mut plain, "output-format");
        assert_eq!(
            plain, "output-format",
            "plain identifier key stays unquoted"
        );
    }

    #[test]
    fn quoting_escapes_control_characters_and_line_separators() {
        let mut js = String::new();
        write_js_string(&mut js, "a\"b\\c\n\r\t\x00\x1b\u{2028}\u{2029}");
        assert_eq!(
            js, "\"a\\\"b\\\\c\\n\\r\\t\\u0000\\u001b\\u2028\\u2029\"",
            "JS string must escape control chars and Unicode line terminators"
        );

        let mut yaml = String::new();
        write_yaml_str(&mut yaml, "x\x00\x07\x7fy");
        assert_eq!(
            yaml, "\"x\\u0000\\u0007\\u007fy\"",
            "YAML string must escape ASCII control chars"
        );

        let mut nu = String::new();
        write_nu_quote(&mut nu, "a\"\\b\n\x00\x1b");
        assert_eq!(
            nu, "\"a\\\"\\\\b\\n\\u{0000}\\u{001b}\"",
            "Nushell string must escape control chars with \\u{{xxxx}}"
        );
    }

    #[test]
    fn flat_comment_collapses_crlf_without_double_spaces() {
        let mut out = String::new();
        write_flat_comment(&mut out, "first\r\nsecond\nthird");
        assert_eq!(
            out, "first second third",
            "CRLF should collapse to one space"
        );
    }

    #[test]
    fn sanitize_ident_handles_symbols_and_leading_digits() {
        assert_eq!(
            sanitize_ident("output-dir"),
            "output_dir",
            "hyphen to underscore"
        );
        assert_eq!(
            sanitize_ident("123path"),
            "arg_123path",
            "leading digit gets prefix"
        );
        assert_eq!(
            sanitize_ident("---"),
            "arg",
            "punctuation-only falls back to arg"
        );
    }
}
