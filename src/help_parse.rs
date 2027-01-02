//! Static `--help` text parser converting `clap`, `cobra`, `click`, `argparse`, `usage`, and
//! GNU-style CLI help output into [`usage::Spec`] and IDE completions.

use usage::{Spec, SpecArg, SpecCommand, SpecCommandBuilder, SpecFlag};

use crate::help_args::{PendingEntry, UsageArg, collect_usage_args, merge_positional_args};
use crate::help_flags::{FlagScopeKind, PendingFlag, build_flags};
use crate::help_text::{
    HelpSection, append_desc, build_subcommands, detect_section_header, infer_bin_from_help,
    is_argparse_subparser_group, is_footer_line, leading_spaces, looks_like_flag_line,
    looks_like_usage_continuation, split_columns, strip_ansi,
};
use crate::model::CliModel;
use crate::target::IdeTarget;

#[derive(Debug, Clone)]
pub(crate) struct ParsedSubcommand {
    pub(crate) name: String,
    pub(crate) aliases: Vec<String>,
    pub(crate) help: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedHelpPage {
    pub(crate) about: Option<String>,
    pub(crate) flags: Vec<SpecFlag>,
    pub(crate) args: Vec<SpecArg>,
    pub(crate) subcommands: Vec<ParsedSubcommand>,
}

/// Parses CLI `--help` output into a structured [`usage::Spec`].
///
/// Recognizes standard help conventions from `clap`, `cobra`, `click`, `argparse`, `usage`,
/// and GNU tools: top-level descriptions, `Usage:` positionals, `Commands:` / `Available Commands:`
/// subcommands and aliases, `Arguments:` / `positional arguments:`, and `Options:` / `Flags:` /
/// `Global Flags:` (plus GNU categorized flag sections) with defaults, choices, and wrapped help.
#[must_use]
pub fn parse_help_text(bin_name: &str, help_text: &str) -> Spec {
    let bin = normalize_bin_name(bin_name, help_text);
    let page = parse_help_page(&bin, help_text);
    let mut cmd_builder = SpecCommandBuilder::new().name(&bin);
    if let Some(ref about) = page.about {
        cmd_builder = cmd_builder.help(about.clone());
    }
    cmd_builder = cmd_builder.flags(page.flags).args(page.args);
    for sub in page.subcommands {
        let mut sub_builder = SpecCommandBuilder::new()
            .name(&sub.name)
            .aliases(sub.aliases);
        if let Some(help) = sub.help {
            sub_builder = sub_builder.help(help);
        }
        cmd_builder = cmd_builder.subcommand(sub_builder.build());
    }
    let mut root = cmd_builder.build();
    stamp_full_cmd(&mut root, &[]);

    let mut spec = Spec::default();
    spec.name.clone_from(&bin);
    spec.bin = bin;
    spec.about = page.about;
    spec.cmd = root;
    spec
}

/// Parses CLI `--help` output and renders a `.usage.kdl` specification document.
#[must_use]
pub fn render_kdl_from_help(bin_name: &str, help_text: &str) -> String {
    let spec = parse_help_text(bin_name, help_text);
    format_spec_kdl(&spec)
}

/// Parses CLI `--help` output and renders IDE-style completions for `target`.
#[must_use]
pub fn render_from_help(bin_name: &str, help_text: &str, target: IdeTarget) -> String {
    let spec = parse_help_text(bin_name, help_text);
    let model = CliModel::from_kdl_spec(spec);
    crate::render_model(&model, target)
}

pub(crate) fn format_spec_kdl(spec: &Spec) -> String {
    let mut text = spec.to_string();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

pub(crate) fn stamp_full_cmd(cmd: &mut SpecCommand, ancestors: &[String]) {
    for sub in cmd.subcommands.values_mut() {
        let mut path = ancestors.to_vec();
        path.push(sub.name.clone());
        sub.full_cmd.clone_from(&path);
        stamp_full_cmd(sub, &path);
    }
}

pub(crate) fn parse_help_page(cmd_name: &str, help_text: &str) -> ParsedHelpPage {
    let clean = strip_ansi(help_text).replace("\r\n", "\n");
    let mut section = HelpSection::Preamble;
    let mut about_lines: Vec<String> = Vec::new();
    let mut post_usage_about: Vec<String> = Vec::new();
    let mut usage_args: Vec<UsageArg> = Vec::new();
    let mut arg_entries: Vec<PendingEntry> = Vec::new();
    let mut cmd_entries: Vec<PendingEntry> = Vec::new();
    let mut flag_entries: Vec<PendingFlag> = Vec::new();
    let mut seen_usage = false;

    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        let indent = leading_spaces(raw_line);
        if trimmed.is_empty() {
            if section == HelpSection::Usage && !usage_args.is_empty() {
                section = HelpSection::Preamble;
            }
            continue;
        }
        if is_footer_line(trimmed) {
            section = HelpSection::Ignored;
            continue;
        }
        if let Some((next_sec, inline_rest)) = detect_section_header(trimmed, indent) {
            section = next_sec;
            if next_sec == HelpSection::Usage {
                seen_usage = true;
                if !inline_rest.is_empty() {
                    collect_usage_args(cmd_name, inline_rest, &mut usage_args);
                }
            }
            continue;
        }

        match section {
            HelpSection::Preamble => {
                if seen_usage && indent > 0 && looks_like_flag_line(trimmed) {
                    section = HelpSection::Flags;
                    push_flag(&mut flag_entries, trimmed, indent, FlagScopeKind::Local);
                } else if !seen_usage {
                    about_lines.push(trimmed.to_owned());
                } else if about_lines.is_empty() && post_usage_about.is_empty() {
                    post_usage_about.push(trimmed.to_owned());
                }
            }
            HelpSection::Usage => {
                if indent > 0 && looks_like_usage_continuation(trimmed, cmd_name) {
                    collect_usage_args(cmd_name, trimmed, &mut usage_args);
                } else if about_lines.is_empty() && post_usage_about.is_empty() {
                    post_usage_about.push(trimmed.to_owned());
                    section = HelpSection::Preamble;
                }
            }
            HelpSection::Commands => push_entry(&mut cmd_entries, trimmed, indent),
            HelpSection::Arguments => {
                // Python `argparse` prints subparsers under `positional arguments:` headed by `{a,b}`.
                if is_argparse_subparser_group(trimmed) {
                    section = HelpSection::Commands;
                } else {
                    push_entry(&mut arg_entries, trimmed, indent);
                }
            }
            HelpSection::Categorized => {
                if indent > 0 && looks_like_flag_line(trimmed) {
                    section = HelpSection::Flags;
                    push_flag(&mut flag_entries, trimmed, indent, FlagScopeKind::Local);
                }
            }
            HelpSection::Flags => {
                push_flag(&mut flag_entries, trimmed, indent, FlagScopeKind::Local);
            }
            HelpSection::GlobalFlags => {
                push_flag(&mut flag_entries, trimmed, indent, FlagScopeKind::Global);
            }
            HelpSection::Ignored => {}
        }
    }

    ParsedHelpPage {
        about: pick_about(&about_lines, &post_usage_about),
        args: merge_positional_args(usage_args, &arg_entries),
        flags: build_flags(&flag_entries),
        subcommands: build_subcommands(&cmd_entries),
    }
}

fn normalize_bin_name(bin_name: &str, help_text: &str) -> String {
    let trimmed = bin_name.trim();
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    infer_bin_from_help(help_text).unwrap_or_else(|| "cli".to_owned())
}

fn pick_about(pre: &[String], post: &[String]) -> Option<String> {
    let chosen = if pre.is_empty() { post } else { pre };
    let line = chosen.first()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

fn push_entry(entries: &mut Vec<PendingEntry>, trimmed: &str, indent: usize) {
    if let Some(last) = entries.last_mut()
        && indent > last.indent + 1
        && split_columns(trimmed).is_none()
    {
        append_desc(&mut last.desc, trimmed);
        return;
    }
    if let Some((left, right)) = split_columns(trimmed) {
        entries.push(PendingEntry {
            left: left.to_owned(),
            desc: right.to_owned(),
            indent,
        });
    } else if !trimmed.contains(' ') {
        entries.push(PendingEntry {
            left: trimmed.to_owned(),
            desc: String::new(),
            indent,
        });
    } else if let Some(last) = entries.last_mut()
        && indent >= last.indent
    {
        append_desc(&mut last.desc, trimmed);
    }
}

fn push_flag(entries: &mut Vec<PendingFlag>, trimmed: &str, indent: usize, scope: FlagScopeKind) {
    if trimmed.starts_with('-') {
        let (spec_part, desc_part) =
            split_columns(trimmed).map_or((trimmed, ""), |(left, right)| (left, right));
        entries.push(PendingFlag {
            spec_text: spec_part.to_owned(),
            desc: desc_part.to_owned(),
            scope,
            indent,
        });
    } else if let Some(last) = entries.last_mut()
        && indent > last.indent
    {
        append_desc(&mut last.desc, trimmed);
    }
}
