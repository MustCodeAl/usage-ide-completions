//! Lowering from `usage-lib` KDL [`usage::Spec`] structures into the normalized [`CliModel`].

use std::collections::BTreeMap;

use crate::model::{
    ArgModel, CliModel, CmdModel, CompleteKind, EffectHint, FlagModel, FlagOccurrence, FlagScope,
    FlagValueModel, Requirement, ValueArity, ValuePresence, ValueSeparator, parse_complete_kind,
};

type CompleterMap = BTreeMap<String, CompleteKind>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MountScope {
    Local,
    Mounted,
}

struct CompleterContext<'a> {
    root: &'a CompleterMap,
    cmd: &'a CompleterMap,
    mount: MountScope,
}

impl CompleterContext<'_> {
    fn resolve(&self, arg: &usage::SpecArg) -> CompleteKind {
        if let Some(ref inline) = arg.complete {
            return parse_complete_kind(inline.type_.as_deref());
        }
        let key = arg.name.to_lowercase();
        match self.mount {
            MountScope::Mounted => self.cmd.get(&key).copied().unwrap_or(CompleteKind::None),
            MountScope::Local => self
                .root
                .get(&key)
                .or_else(|| self.cmd.get(&key))
                .copied()
                .unwrap_or(CompleteKind::None),
        }
    }
}

struct FlagValueSettings<'a> {
    fallback_long: Option<&'a str>,
    presence: ValuePresence,
    separator: ValueSeparator,
}

impl CliModel {
    /// Builds a normalized [`CliModel`] from a parsed `usage-lib` KDL [`usage::Spec`].
    #[must_use]
    pub(crate) fn from_kdl_spec(spec: usage::Spec) -> Self {
        let usage::Spec {
            name: spec_name,
            bin,
            about,
            cmd,
            complete: raw_complete,
            ..
        } = spec;

        let root_completers: CompleterMap = raw_complete
            .into_iter()
            .map(|(k, v)| (k, parse_complete_kind(v.type_.as_deref())))
            .collect();

        let name = if !bin.trim().is_empty() {
            bin
        } else if !spec_name.trim().is_empty() {
            spec_name
        } else if !cmd.name.trim().is_empty() {
            cmd.name.clone()
        } else {
            "cli".to_owned()
        };
        let description = non_empty_string(about).or_else(|| non_empty_string(cmd.help.clone()));
        let mut root = cmd_from_kdl(&root_completers, cmd);
        root.name.clone_from(&name);
        if root.description.is_none() {
            root.description = description;
        }
        Self { name, root }
    }
}

const fn effect_from_kdl(effect: Option<usage::SpecCommandEffect>) -> EffectHint {
    match effect {
        Some(usage::SpecCommandEffect::Read) => EffectHint::Read,
        Some(usage::SpecCommandEffect::Write) => EffectHint::Write,
        Some(usage::SpecCommandEffect::Destructive) => EffectHint::Destructive,
        None => EffectHint::Unspecified,
    }
}

fn non_empty_string(opt: Option<String>) -> Option<String> {
    opt.filter(|s| !s.trim().is_empty())
}

fn cmd_from_kdl(root_completers: &CompleterMap, cmd: usage::SpecCommand) -> CmdModel {
    let mount = if cmd.mounted {
        MountScope::Mounted
    } else {
        MountScope::Local
    };
    let cmd_completers: CompleterMap = cmd
        .complete
        .into_iter()
        .map(|(k, v)| (k, parse_complete_kind(v.type_.as_deref())))
        .collect();
    let ctx = CompleterContext {
        root: root_completers,
        cmd: &cmd_completers,
        mount,
    };

    let mut flags = Vec::with_capacity(cmd.flags.len());
    for flag in cmd.flags {
        if !flag.hide
            && let Some(model) = flag_from_kdl(&ctx, flag)
        {
            flags.push(model);
        }
    }

    let mut args = Vec::with_capacity(cmd.args.len());
    for arg in cmd.args {
        if !arg.hide {
            args.push(arg_from_kdl(&ctx, arg));
        }
    }

    let mut subcommands = Vec::with_capacity(cmd.subcommands.len());
    for sub in cmd.subcommands.into_values() {
        if !sub.hide {
            subcommands.push(cmd_from_kdl(root_completers, sub));
        }
    }

    CmdModel {
        name: cmd.name,
        aliases: cmd.aliases,
        description: non_empty_string(cmd.help).or_else(|| non_empty_string(cmd.help_long)),
        effect: effect_from_kdl(cmd.effect),
        flags,
        args,
        subcommands,
    }
}

fn flag_from_kdl(ctx: &CompleterContext<'_>, flag: usage::SpecFlag) -> Option<FlagModel> {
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
    let settings = FlagValueSettings {
        fallback_long: flag.long.first().map(String::as_str),
        presence: if flag.value_optional || flag.default_missing.is_some() {
            ValuePresence::Optional
        } else {
            ValuePresence::Required
        },
        separator: if flag.require_equals {
            ValueSeparator::EqualsOnly
        } else {
            ValueSeparator::SpaceOrEquals
        },
    };
    let value = flag.arg.map(|arg| flag_value_from_kdl(ctx, &settings, arg));

    Some(FlagModel {
        shorts: flag.short,
        longs: flag.long,
        description: non_empty_string(flag.help).or_else(|| non_empty_string(flag.help_first_line)),
        scope,
        occurrence,
        requirement,
        effect: effect_from_kdl(flag.effect),
        conflicts: flag.conflicts,
        requires: flag.requires,
        value,
    })
}

fn flag_value_from_kdl(
    ctx: &CompleterContext<'_>,
    settings: &FlagValueSettings<'_>,
    arg: usage::SpecArg,
) -> FlagValueModel {
    let complete = ctx.resolve(&arg);
    let name = if arg.name.trim().is_empty() {
        settings.fallback_long.unwrap_or("value").to_owned()
    } else {
        arg.name
    };
    let presence = if settings.presence == ValuePresence::Optional || !arg.required {
        ValuePresence::Optional
    } else {
        ValuePresence::Required
    };
    let arity = if arg.var {
        ValueArity::Variadic
    } else {
        ValueArity::Single
    };
    let choices = arg.choices.map_or_else(Vec::new, |c| c.choices);
    FlagValueModel {
        name,
        presence,
        arity,
        separator: settings.separator,
        choices,
        complete,
    }
}

fn arg_from_kdl(ctx: &CompleterContext<'_>, arg: usage::SpecArg) -> ArgModel {
    let complete = ctx.resolve(&arg);
    let choices = arg.choices.map_or_else(Vec::new, |c| c.choices);
    ArgModel {
        name: arg.name,
        description: non_empty_string(arg.help).or_else(|| non_empty_string(arg.help_first_line)),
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
        complete,
    }
}
