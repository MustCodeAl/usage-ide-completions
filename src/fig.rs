//! Open-source `withfig/autocomplete` (`Fig.Spec`) TypeScript and JSON completion renderer.
//!
//! Emits the MIT-licensed `Fig.Spec` format consumed by Warp Terminal, Microsoft Inshellisense,
//! and community completion runtimes (originated by Fig before its AWS `CodeWhisperer` / Amazon Q
//! Developer CLI / Kiro CLI transition).

use serde_json::{Map, Value, json};

use crate::model::{
    ArgModel, CliModel, CmdModel, CompleteKind, EffectHint, FlagModel, FlagOccurrence, FlagScope,
    Requirement, ValueArity, ValuePresence, ValueSeparator,
};

/// Controls whether the generated TypeScript file includes a leading comment banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HeaderComment {
    /// Include an auto-generated header comment naming the target ecosystem.
    #[default]
    Include,
    /// Omit the leading comment header.
    Omit,
}

/// Controls the TypeScript export wrapper emitted around `completionSpec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ModuleExport {
    /// Emit `const completionSpec: Fig.Spec = ...; export default completionSpec;`.
    #[default]
    DefaultExport,
    /// Emit `const completionSpec: Fig.Spec = ...;` without `export default`.
    ConstOnly,
}

/// Target dialect for `withfig/autocomplete` (`Fig.Spec`) TypeScript modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FigDialect {
    /// Warp Terminal `withfig/autocomplete` `Fig.Spec` module.
    #[default]
    Warp,
    /// Microsoft Inshellisense `Fig.Spec` module with `@withfig/autocomplete-types` reference.
    Inshellisense,
    /// Generic open-source `withfig/autocomplete` `Fig.Spec` module.
    Fig,
}

/// Configuration options for rendering `withfig/autocomplete` (`Fig.Spec`) TypeScript modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FigOptions {
    /// Target dialect header and type reference style.
    pub dialect: FigDialect,
    /// Whether to include a leading auto-generated comment banner.
    pub header: HeaderComment,
    /// Whether to emit `export default completionSpec;`.
    pub export: ModuleExport,
}

impl FigOptions {
    /// Creates default options configured for [`FigDialect::Warp`].
    #[must_use]
    pub const fn new() -> Self {
        Self::for_dialect(FigDialect::Warp)
    }

    /// Creates options configured for a specific [`FigDialect`].
    #[must_use]
    pub const fn for_dialect(dialect: FigDialect) -> Self {
        Self {
            dialect,
            header: HeaderComment::Include,
            export: ModuleExport::DefaultExport,
        }
    }

    /// Controls whether generated TypeScript begins with a target-specific banner comment.
    #[must_use]
    pub const fn with_header(mut self, header: HeaderComment) -> Self {
        self.header = header;
        self
    }

    /// Controls whether generated TypeScript ends with `export default completionSpec;`.
    #[must_use]
    pub const fn with_export(mut self, export: ModuleExport) -> Self {
        self.export = export;
        self
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<HeaderComment>();
    assert_send_sync::<ModuleExport>();
    assert_send_sync::<FigDialect>();
    assert_send_sync::<FigOptions>();
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandLevel {
    Root,
    Subcommand,
}

pub(crate) struct ValueSpec<'a> {
    pub(crate) name: &'a str,
    pub(crate) description: Option<&'a str>,
    pub(crate) choices: &'a [String],
    pub(crate) complete: CompleteKind,
    pub(crate) presence: ValuePresence,
    pub(crate) arity: ValueArity,
}

/// Renders a pure JSON `withfig/autocomplete` (`Fig.Spec`) completion object.
#[must_use]
pub(crate) fn render_fig_json(model: &CliModel) -> Value {
    command_to_json(&model.root, CommandLevel::Root)
}

fn command_to_json(cmd: &CmdModel, level: CommandLevel) -> Value {
    let mut obj = Map::new();
    if level == CommandLevel::Subcommand && !cmd.aliases.is_empty() {
        let mut names = Vec::with_capacity(1 + cmd.aliases.len());
        names.push(Value::String(cmd.name.clone()));
        names.extend(cmd.aliases.iter().cloned().map(Value::String));
        obj.insert("name".to_owned(), Value::Array(names));
    } else {
        obj.insert("name".to_owned(), Value::String(cmd.name.clone()));
    }
    if let Some(ref desc) = cmd.description {
        obj.insert("description".to_owned(), Value::String(desc.clone()));
    }
    if cmd.effect == EffectHint::Destructive {
        obj.insert("isDangerous".to_owned(), Value::Bool(true));
    }
    if !cmd.subcommands.is_empty() {
        let subs: Vec<Value> = cmd
            .subcommands
            .iter()
            .map(|s| command_to_json(s, CommandLevel::Subcommand))
            .collect();
        obj.insert("subcommands".to_owned(), Value::Array(subs));
    }
    if !cmd.flags.is_empty() {
        let opts: Vec<Value> = cmd
            .flags
            .iter()
            .map(|flag| flag_to_json(flag, &cmd.flags))
            .collect();
        obj.insert("options".to_owned(), Value::Array(opts));
    }
    match cmd.args.as_slice() {
        [] => {}
        [single] => {
            obj.insert("args".to_owned(), arg_to_json(single));
        }
        many => {
            let args: Vec<Value> = many.iter().map(arg_to_json).collect();
            obj.insert("args".to_owned(), Value::Array(args));
        }
    }
    Value::Object(obj)
}

fn flag_to_json(flag: &FlagModel, siblings: &[FlagModel]) -> Value {
    let mut obj = Map::new();
    let mut names = flag_names(flag);
    let name_val = if names.len() == 1 {
        names
            .pop()
            .map_or_else(|| Value::Array(Vec::new()), Value::String)
    } else {
        Value::Array(names.into_iter().map(Value::String).collect())
    };
    obj.insert("name".to_owned(), name_val);

    if let Some(ref desc) = flag.description {
        obj.insert("description".to_owned(), Value::String(desc.clone()));
    }
    if flag.scope == FlagScope::Global {
        obj.insert("isPersistent".to_owned(), Value::Bool(true));
    }
    if flag.occurrence == FlagOccurrence::Repeatable {
        obj.insert("isRepeatable".to_owned(), Value::Bool(true));
    }
    if flag.requirement == Requirement::Required {
        obj.insert("isRequired".to_owned(), Value::Bool(true));
    }
    if flag.effect == EffectHint::Destructive {
        obj.insert("isDangerous".to_owned(), Value::Bool(true));
    }
    let exclusive_on = resolve_flag_refs(&flag.conflicts, siblings);
    if !exclusive_on.is_empty() {
        obj.insert("exclusiveOn".to_owned(), json!(exclusive_on));
    }
    let depends_on = resolve_flag_refs(&flag.requires, siblings);
    if !depends_on.is_empty() {
        obj.insert("dependsOn".to_owned(), json!(depends_on));
    }
    if let Some(ref val) = flag.value {
        if val.separator == ValueSeparator::EqualsOnly {
            obj.insert("requiresSeparator".to_owned(), Value::Bool(true));
        }
        let spec = ValueSpec {
            name: &val.name,
            description: None,
            choices: &val.choices,
            complete: val.complete,
            presence: val.presence,
            arity: val.arity,
        };
        obj.insert("args".to_owned(), value_spec_to_json(&spec));
    }
    Value::Object(obj)
}

fn arg_to_json(arg: &ArgModel) -> Value {
    let spec = ValueSpec {
        name: &arg.name,
        description: arg.description.as_deref(),
        choices: &arg.choices,
        complete: arg.complete,
        presence: match arg.requirement {
            Requirement::Required => ValuePresence::Required,
            Requirement::Optional => ValuePresence::Optional,
        },
        arity: arg.arity,
    };
    value_spec_to_json(&spec)
}

fn value_spec_to_json(spec: &ValueSpec<'_>) -> Value {
    let mut obj = Map::new();
    obj.insert("name".to_owned(), Value::String(spec.name.to_owned()));
    if let Some(desc) = spec.description {
        obj.insert("description".to_owned(), Value::String(desc.to_owned()));
    }
    if spec.presence == ValuePresence::Optional {
        obj.insert("isOptional".to_owned(), Value::Bool(true));
    }
    if spec.arity == ValueArity::Variadic {
        obj.insert("isVariadic".to_owned(), Value::Bool(true));
    }
    if !spec.choices.is_empty() {
        obj.insert("suggestions".to_owned(), json!(spec.choices));
    }
    if let Some(template) = fig_template(spec.complete) {
        obj.insert("template".to_owned(), Value::String(template.to_owned()));
    }
    Value::Object(obj)
}

pub(crate) fn flag_names(flag: &FlagModel) -> Vec<String> {
    let mut names = Vec::with_capacity(flag.shorts.len() + flag.longs.len());
    for &short in &flag.shorts {
        names.push(format!("-{short}"));
    }
    for long in &flag.longs {
        names.push(format!("--{long}"));
    }
    names
}

pub(crate) fn resolve_flag_refs(selectors: &[String], siblings: &[FlagModel]) -> Vec<String> {
    let mut resolved = Vec::new();
    for selector in selectors {
        let token = siblings
            .iter()
            .find(|flag| flag.matches_selector(selector))
            .and_then(FlagModel::primary_token)
            .or_else(|| selector.starts_with('-').then(|| selector.clone()));
        if let Some(token) = token
            && !resolved.contains(&token)
        {
            resolved.push(token);
        }
    }
    resolved
}

pub(crate) const fn fig_template(complete: CompleteKind) -> Option<&'static str> {
    match complete {
        CompleteKind::Dir => Some("folders"),
        CompleteKind::File => Some("filepaths"),
        CompleteKind::Command | CompleteKind::None => None,
    }
}
