//! Normalized CLI metadata intermediate representation shared across all IDE-style
//! terminal completion renderers (built from compiled `usage-rs` specs or `usage-lib` KDL).

use std::borrow::Cow;

use usage_rs::spec::{ArgMeta, CommandMeta, Effect, FlagMeta, Spec};

/// Semantic effect classification mapped onto terminal warnings (for example `isDangerous`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum EffectHint {
    #[default]
    Unspecified,
    Read,
    Write,
    Destructive,
}

/// Completion value hint normalized across `usage-rs` and `usage-lib`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompleteKind {
    File,
    Dir,
    Command,
    None,
}

/// Whether a flag applies only to its declaring command or propagates to subcommands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlagScope {
    Local,
    Global,
}

/// Whether a flag can appear only once or be repeated across invocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlagOccurrence {
    Single,
    Repeatable,
}

/// Whether a flag or positional argument is required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Requirement {
    Optional,
    Required,
}

/// Whether a value-taking flag's value can be omitted (for example via `default_missing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValuePresence {
    Required,
    Optional,
}

/// Whether one occurrence consumes a single value or multiple variadic values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueArity {
    Single,
    Variadic,
}

/// Separator constraint between a flag name and its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueSeparator {
    SpaceOrEquals,
    EqualsOnly,
}

/// Normalized root CLI specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CliModel {
    pub(crate) name: String,
    pub(crate) root: CmdModel,
}

/// Normalized command or subcommand node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CmdModel {
    pub(crate) name: String,
    pub(crate) aliases: Vec<String>,
    pub(crate) description: Option<String>,
    pub(crate) effect: EffectHint,
    pub(crate) flags: Vec<FlagModel>,
    pub(crate) args: Vec<ArgModel>,
    pub(crate) subcommands: Vec<CmdModel>,
}

/// Value specification for a flag that accepts an argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FlagValueModel {
    pub(crate) name: String,
    pub(crate) presence: ValuePresence,
    pub(crate) arity: ValueArity,
    pub(crate) separator: ValueSeparator,
    pub(crate) choices: Vec<String>,
    pub(crate) complete: CompleteKind,
}

/// Normalized CLI flag/option node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FlagModel {
    pub(crate) shorts: Vec<char>,
    pub(crate) longs: Vec<String>,
    pub(crate) description: Option<String>,
    pub(crate) scope: FlagScope,
    pub(crate) occurrence: FlagOccurrence,
    pub(crate) requirement: Requirement,
    pub(crate) effect: EffectHint,
    pub(crate) conflicts: Vec<String>,
    pub(crate) requires: Vec<String>,
    pub(crate) value: Option<FlagValueModel>,
}

impl FlagModel {
    /// Primary identifier for the flag without leading dashes (first long name, else first short).
    #[must_use]
    pub(crate) fn primary_key(&self) -> Option<Cow<'_, str>> {
        self.longs
            .first()
            .map(|long| Cow::Borrowed(long.as_ref()))
            .or_else(|| self.shorts.first().map(|s| Cow::Owned(s.to_string())))
    }

    /// Primary CLI token including leading dashes (`--long`, else `-s`).
    #[must_use]
    pub(crate) fn primary_token(&self) -> Option<String> {
        self.longs
            .first()
            .map(|long| format!("--{long}"))
            .or_else(|| self.shorts.first().map(|short| format!("-{short}")))
    }

    /// Returns whether `selector` (for example `--quiet`, `-q`, or `quiet`) refers to this flag.
    #[must_use]
    pub(crate) fn matches_selector(&self, selector: &str) -> bool {
        if let Some(long) = selector.strip_prefix("--") {
            return self.longs.iter().any(|candidate| candidate == long);
        }
        if let Some(short_str) = selector.strip_prefix('-') {
            let mut chars = short_str.chars();
            return match (chars.next(), chars.next()) {
                (Some(ch), None) => self.shorts.contains(&ch),
                _ => false,
            };
        }
        if self.longs.iter().any(|candidate| candidate == selector) {
            return true;
        }
        let mut chars = selector.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) => self.shorts.contains(&ch),
            _ => false,
        }
    }
}

/// Normalized positional argument node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArgModel {
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) requirement: Requirement,
    pub(crate) arity: ValueArity,
    pub(crate) choices: Vec<String>,
    pub(crate) complete: CompleteKind,
}

impl CliModel {
    /// Builds a normalized [`CliModel`] from a compiled `usage-rs` [`Spec`].
    #[must_use]
    pub(crate) fn from_usage_spec(spec: &Spec<'_>) -> Self {
        let name = spec
            .bin
            .filter(|s| !s.trim().is_empty())
            .or_else(|| (!spec.name.trim().is_empty()).then_some(spec.name))
            .or_else(|| (!spec.root.cmd().name.trim().is_empty()).then_some(spec.root.cmd().name))
            .unwrap_or("cli")
            .to_owned();
        let description = spec
            .about
            .or_else(|| spec.root.about())
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned);
        let mut root = cmd_from_meta(spec.root);
        root.name.clone_from(&name);
        if root.description.is_none() {
            root.description = description;
        }
        Self { name, root }
    }

    /// Builds a normalized [`CliModel`] from a parsed `usage-lib` KDL [`usage::Spec`].
    #[cfg(feature = "kdl")]
    #[must_use]
    pub(crate) fn from_kdl_spec(spec: &usage::Spec) -> Self {
        let name = if !spec.bin.trim().is_empty() {
            spec.bin.clone()
        } else if !spec.name.trim().is_empty() {
            spec.name.clone()
        } else if !spec.cmd.name.trim().is_empty() {
            spec.cmd.name.clone()
        } else {
            "cli".to_owned()
        };
        let description = spec
            .about
            .as_deref()
            .or(spec.cmd.help.as_deref())
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned);
        let mut root = cmd_from_kdl(spec, &spec.cmd);
        root.name.clone_from(&name);
        if root.description.is_none() {
            root.description = description;
        }
        Self { name, root }
    }
}

fn cmd_from_meta(meta: &CommandMeta<'_>) -> CmdModel {
    let mut flags = Vec::with_capacity(meta.flags().len());
    for flag in meta.flags() {
        if !flag.hide()
            && let Some(model) = flag_from_meta(flag)
        {
            flags.push(model);
        }
    }

    let mut args = Vec::with_capacity(meta.args().len());
    for arg in meta.args() {
        if !arg.hide() {
            args.push(arg_from_meta(arg));
        }
    }

    let mut subcommands = Vec::with_capacity(meta.subcommands().len());
    for &sub in meta.subcommands() {
        if !sub.hide() {
            subcommands.push(cmd_from_meta(sub));
        }
    }

    let hidden_aliases = meta.hidden_aliases();
    let aliases = meta
        .cmd()
        .aliases
        .iter()
        .copied()
        .filter(|alias| !hidden_aliases.contains(alias))
        .map(ToOwned::to_owned)
        .collect();

    CmdModel {
        name: meta.cmd().name.to_owned(),
        aliases,
        description: meta
            .about()
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned),
        effect: effect_from_usage(meta.effect()),
        flags,
        args,
        subcommands,
    }
}

const fn effect_from_usage(effect: Option<Effect>) -> EffectHint {
    match effect {
        Some(Effect::Read) => EffectHint::Read,
        Some(Effect::Write) => EffectHint::Write,
        Some(Effect::Destructive) => EffectHint::Destructive,
        None => EffectHint::Unspecified,
    }
}

fn flag_from_meta(meta: &FlagMeta<'_>) -> Option<FlagModel> {
    let hidden_shorts = meta.hidden_shorts();
    let hidden_longs = meta.hidden_longs();
    let shorts: Vec<char> = meta
        .flag()
        .shorts
        .iter()
        .copied()
        .filter(|b| !hidden_shorts.contains(b))
        .map(char::from)
        .collect();
    let longs: Vec<String> = meta
        .flag()
        .longs
        .iter()
        .copied()
        .filter(|l| !hidden_longs.contains(l))
        .map(ToOwned::to_owned)
        .collect();
    if shorts.is_empty() && longs.is_empty() {
        return None;
    }

    let scope = if meta.flag().global {
        FlagScope::Global
    } else {
        FlagScope::Local
    };
    let occurrence = if meta.repeatable()
        || meta.count()
        || meta.flag().variadic
        || meta.var_min().is_some()
        || meta.var_max().is_some()
    {
        FlagOccurrence::Repeatable
    } else {
        FlagOccurrence::Single
    };
    let requirement = if meta.required() {
        Requirement::Required
    } else {
        Requirement::Optional
    };
    let value = meta
        .flag()
        .takes_value
        .then(|| flag_value_from_meta(meta, &longs));

    Some(FlagModel {
        shorts,
        longs,
        description: meta
            .help()
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned),
        scope,
        occurrence,
        requirement,
        effect: effect_from_usage(meta.effect()),
        conflicts: meta
            .conflicts()
            .iter()
            .copied()
            .map(ToOwned::to_owned)
            .collect(),
        requires: meta
            .requires()
            .iter()
            .copied()
            .map(ToOwned::to_owned)
            .collect(),
        value,
    })
}

fn flag_value_from_meta(meta: &FlagMeta<'_>, longs: &[String]) -> FlagValueModel {
    let name = meta
        .value_name()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| longs.first().map(String::as_str))
        .unwrap_or("value")
        .to_owned();
    let presence = if meta.flag().value_optional
        || meta.value_optional()
        || meta.flag().default_missing.is_some()
    {
        ValuePresence::Optional
    } else {
        ValuePresence::Required
    };
    let arity = if meta.flag().variadic {
        ValueArity::Variadic
    } else {
        ValueArity::Single
    };
    let separator = if meta.flag().require_equals {
        ValueSeparator::EqualsOnly
    } else {
        ValueSeparator::SpaceOrEquals
    };
    FlagValueModel {
        name,
        presence,
        arity,
        separator,
        choices: meta
            .choices()
            .iter()
            .copied()
            .map(ToOwned::to_owned)
            .collect(),
        complete: parse_complete_kind(meta.complete_type()),
    }
}

fn arg_from_meta(meta: &ArgMeta<'_>) -> ArgModel {
    ArgModel {
        name: meta.arg().name.to_owned(),
        description: meta
            .help()
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned),
        requirement: if meta.arg().required {
            Requirement::Required
        } else {
            Requirement::Optional
        },
        arity: if meta.arg().var {
            ValueArity::Variadic
        } else {
            ValueArity::Single
        },
        choices: meta
            .choices()
            .iter()
            .copied()
            .map(ToOwned::to_owned)
            .collect(),
        complete: parse_complete_kind(meta.complete_type()),
    }
}

#[cfg(feature = "kdl")]
const fn effect_from_kdl(effect: Option<usage::SpecCommandEffect>) -> EffectHint {
    match effect {
        Some(usage::SpecCommandEffect::Read) => EffectHint::Read,
        Some(usage::SpecCommandEffect::Write) => EffectHint::Write,
        Some(usage::SpecCommandEffect::Destructive) => EffectHint::Destructive,
        None => EffectHint::Unspecified,
    }
}

#[cfg(feature = "kdl")]
fn cmd_from_kdl(spec: &usage::Spec, cmd: &usage::SpecCommand) -> CmdModel {
    let mut flags = Vec::with_capacity(cmd.flags.len());
    for flag in &cmd.flags {
        if !flag.hide
            && let Some(model) = flag_from_kdl(spec, cmd, flag)
        {
            flags.push(model);
        }
    }

    let mut args = Vec::with_capacity(cmd.args.len());
    for arg in &cmd.args {
        if !arg.hide {
            args.push(arg_from_kdl(spec, cmd, arg));
        }
    }

    let mut subcommands = Vec::with_capacity(cmd.subcommands.len());
    for sub in cmd.subcommands.values() {
        if !sub.hide {
            subcommands.push(cmd_from_kdl(spec, sub));
        }
    }

    CmdModel {
        name: cmd.name.clone(),
        aliases: cmd.aliases.clone(),
        description: cmd
            .help
            .as_deref()
            .or(cmd.help_long.as_deref())
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned),
        effect: effect_from_kdl(cmd.effect),
        flags,
        args,
        subcommands,
    }
}

#[cfg(feature = "kdl")]
fn flag_from_kdl(
    spec: &usage::Spec,
    cmd: &usage::SpecCommand,
    flag: &usage::SpecFlag,
) -> Option<FlagModel> {
    if flag.short.is_empty() && flag.long.is_empty() {
        return None;
    }

    let scope = if flag.global {
        FlagScope::Global
    } else {
        FlagScope::Local
    };
    let occurrence = if flag.var || flag.count || flag.var_min.is_some() || flag.var_max.is_some() {
        FlagOccurrence::Repeatable
    } else {
        FlagOccurrence::Single
    };
    let requirement = if flag.required {
        Requirement::Required
    } else {
        Requirement::Optional
    };
    let value = flag
        .arg
        .as_ref()
        .map(|arg| flag_value_from_kdl(spec, cmd, flag, arg));

    Some(FlagModel {
        shorts: flag.short.clone(),
        longs: flag.long.clone(),
        description: flag
            .help
            .as_deref()
            .or(flag.help_first_line.as_deref())
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned),
        scope,
        occurrence,
        requirement,
        effect: effect_from_kdl(flag.effect),
        conflicts: flag.conflicts.clone(),
        requires: flag.requires.clone(),
        value,
    })
}

#[cfg(feature = "kdl")]
fn flag_value_from_kdl(
    spec: &usage::Spec,
    cmd: &usage::SpecCommand,
    flag: &usage::SpecFlag,
    arg: &usage::SpecArg,
) -> FlagValueModel {
    let name = if arg.name.trim().is_empty() {
        flag.long
            .first()
            .cloned()
            .unwrap_or_else(|| "value".to_owned())
    } else {
        arg.name.clone()
    };
    let presence = if flag.value_optional || flag.default_missing.is_some() || !arg.required {
        ValuePresence::Optional
    } else {
        ValuePresence::Required
    };
    let arity = if arg.var {
        ValueArity::Variadic
    } else {
        ValueArity::Single
    };
    let separator = if flag.require_equals {
        ValueSeparator::EqualsOnly
    } else {
        ValueSeparator::SpaceOrEquals
    };
    let choices = arg
        .choices
        .as_ref()
        .map_or_else(Vec::new, |c| c.choices.clone());
    let complete = spec.completer(cmd, arg).and_then(|c| c.type_.as_deref());
    FlagValueModel {
        name,
        presence,
        arity,
        separator,
        choices,
        complete: parse_complete_kind(complete),
    }
}

#[cfg(feature = "kdl")]
fn arg_from_kdl(spec: &usage::Spec, cmd: &usage::SpecCommand, arg: &usage::SpecArg) -> ArgModel {
    let choices = arg
        .choices
        .as_ref()
        .map_or_else(Vec::new, |c| c.choices.clone());
    let complete = spec.completer(cmd, arg).and_then(|c| c.type_.as_deref());
    ArgModel {
        name: arg.name.clone(),
        description: arg
            .help
            .as_deref()
            .or(arg.help_first_line.as_deref())
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned),
        requirement: if arg.required {
            Requirement::Required
        } else {
            Requirement::Optional
        },
        arity: if arg.var {
            ValueArity::Variadic
        } else {
            ValueArity::Single
        },
        choices,
        complete: parse_complete_kind(complete),
    }
}

pub(crate) fn parse_complete_kind(raw: Option<&str>) -> CompleteKind {
    let Some(kind) = raw else {
        return CompleteKind::None;
    };
    let base = kind.split(':').next().unwrap_or(kind);
    match base {
        "dir" => CompleteKind::Dir,
        "file" | "path" | "executable" => CompleteKind::File,
        "command" | "command_args" => CompleteKind::Command,
        _ => CompleteKind::None,
    }
}
