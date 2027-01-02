//! Generate IDE-style terminal completions and `.usage.kdl` specs directly from [`usage_rs`]
//! CLIs, `.usage.kdl` files, installed `usage`-powered CLI binaries, `#USAGE` scripts, or any
//! CLI's `--help` output, with transparent `usage` CLI pass-through and [`jdx_err::Diagnostic`]
//! reporting.
//!
//! Supported targets via [`IdeTarget`]:
//! - Warp Terminal ([`IdeTarget::Warp`] `withfig/autocomplete` `Fig.Spec` TypeScript and [`IdeTarget::WarpWorkflows`] `~/.warp/workflows/<bin>.yaml`)
//! - Microsoft Inshellisense ([`IdeTarget::Inshellisense`] `withfig/autocomplete` `Fig.Spec` TypeScript and [`IdeTarget::InshellisenseJson`] pure JSON)
//! - Carapace ([`IdeTarget::Carapace`] `carapace-spec` YAML for Bash, Zsh, Fish, Nushell, PowerShell, Elvish, Oil, Xonsh, and Cmd)
//! - Nushell ([`IdeTarget::Nushell`] typed `export extern` definitions with custom choice completers)
//! - Generic `withfig/autocomplete` `Fig.Spec` ([`IdeTarget::Fig`], the open-source MIT format originated by Fig before its AWS `CodeWhisperer` / Amazon Q Developer CLI / Kiro CLI transition, consumed today by Warp Terminal, Microsoft Inshellisense, and community runtimes)
//!
//! ```rust
//! use usage_ide_completions::{IdeTarget, render};
//! use usage_rs::{Cli, Subcommands};
//!
//! #[derive(Debug, Cli)]
//! #[usage(bin = "demo", about = "Demo CLI")]
//! struct DemoCli {
//!     #[usage(subcommand)]
//!     cmd: DemoCmd,
//! }
//!
//! #[derive(Debug, Subcommands)]
//! enum DemoCmd {
//!     /// Inspect project health.
//!     Check,
//! }
//!
//! let warp_ts = render(DemoCli::spec(), IdeTarget::Warp);
//! assert!(warp_ts.contains("const completionSpec: Fig.Spec"));
//!
//! let carapace_yaml = render(DemoCli::spec(), IdeTarget::Carapace);
//! assert!(carapace_yaml.contains("name: \"demo\""));
//! ```

#![forbid(unsafe_code)]

#[cfg(feature = "kdl")]
mod auto_discover;
mod carapace;
#[cfg(feature = "kdl")]
mod command_spec;
#[cfg(feature = "kdl")]
mod discover;
mod error;
mod fig;
mod fig_ts;
mod format;
#[cfg(feature = "kdl")]
mod help_args;
#[cfg(feature = "kdl")]
mod help_discover;
#[cfg(feature = "kdl")]
mod help_flags;
#[cfg(feature = "kdl")]
mod help_parse;
#[cfg(feature = "kdl")]
mod help_text;
mod install;
mod model;
#[cfg(feature = "kdl")]
mod model_kdl;
mod nushell;
#[cfg(feature = "kdl")]
mod probe;
mod target;
#[cfg(feature = "kdl")]
mod usage_cli;
#[cfg(feature = "kdl")]
mod usage_delegate;
#[cfg(feature = "kdl")]
mod usage_passthrough;
mod warp_workflows;

use serde_json::Value;
use usage_rs::spec::Spec;

#[cfg(feature = "kdl")]
pub use crate::auto_discover::{
    DiscoveredAppSpec, DiscoveredSpecSource, SpecDiscoveryMode, discover_app_spec_with_fallback,
    discover_app_spec_with_mode, render_from_app_auto,
};
#[cfg(feature = "kdl")]
pub use crate::command_spec::UsageCommandSpec;
#[cfg(feature = "kdl")]
pub use crate::discover::{
    AppDiscoveryOptions, DEFAULT_PROBE_COMMANDS, DEFAULT_PROBE_TIMEOUT, DiscoveredSpec,
    RenderedAppCompletion, discover_app_spec, discover_app_spec_with, discover_script_spec,
    render_from_app, render_from_app_with, render_from_script_file,
};
pub use crate::error::UsageIdeCompletionsError;
#[cfg(feature = "kdl")]
pub use crate::error::{KdlParseError, ProbeFailure};
pub use crate::fig::{FigDialect, FigOptions, HeaderComment, ModuleExport};
#[cfg(feature = "kdl")]
pub use crate::help_discover::{
    DEFAULT_HELP_MAX_COMMANDS, DEFAULT_HELP_MAX_DEPTH, HelpDiscoverOptions, discover_from_help,
    render_from_help_app, render_kdl_from_help_app,
};
#[cfg(feature = "kdl")]
pub use crate::help_parse::{parse_help_text, render_from_help, render_kdl_from_help};
pub use crate::install::{
    GENERATED_FILE_MARKER, InstallOutcome, InstallStatus, OverwritePolicy, install_completion,
    install_completion_in,
};
pub use crate::target::{CompletionTarget, IdeTarget, UsageShell};
#[cfg(feature = "kdl")]
pub use crate::usage_cli::{
    CompletionSpecSource, DEFAULT_USAGE_BIN, DelegationMode, GenerateCompletionRequest,
    GeneratedCompletion, USAGE_BIN_ENV_VAR, generate_completion, render_from_usage_cmd,
    resolve_default_usage_bin,
};
#[cfg(feature = "kdl")]
pub use crate::usage_delegate::{
    UsageCliDelegationOptions, UsageCliDelivery, delegate_usage_cli_completion,
};
#[cfg(feature = "kdl")]
pub use crate::usage_passthrough::{
    PassthroughExit, UsagePassthroughOptions, forward_usage_cli, resolve_real_usage_binary,
};
pub use crate::warp_workflows::{WarpWorkflow, WarpWorkflowArg, render_warp_workflows_yaml};
#[cfg(feature = "kdl")]
pub use usage::Spec as UsageSpec;

use crate::carapace::render_carapace_yaml;
use crate::fig::render_fig_json;
use crate::fig_ts::render_fig_ts;
use crate::model::CliModel;
use crate::nushell::render_nushell_module;
use crate::warp_workflows::synthesize_workflows;

/// Renders IDE-style completions for `target` directly from a compiled `usage-rs` [`Spec`].
#[must_use]
pub fn render(spec: &Spec<'_>, target: IdeTarget) -> String {
    let model = CliModel::from_usage_spec(spec);
    render_model(&model, target)
}

/// Renders a `withfig/autocomplete` (`Fig.Spec`) TypeScript module with custom [`FigOptions`].
#[must_use]
pub fn render_fig_spec(spec: &Spec<'_>, options: FigOptions) -> String {
    let model = CliModel::from_usage_spec(spec);
    render_fig_ts(&model, options)
}

/// Renders a `withfig/autocomplete` (`Fig.Spec`) object as a typed [`serde_json::Value`].
#[must_use]
pub fn render_fig_json_value(spec: &Spec<'_>) -> Value {
    let model = CliModel::from_usage_spec(spec);
    render_fig_json(&model)
}

/// Renders a Carapace YAML specification from a compiled `usage-rs` [`Spec`].
#[must_use]
pub fn render_carapace_spec(spec: &Spec<'_>) -> String {
    let model = CliModel::from_usage_spec(spec);
    render_carapace_yaml(&model)
}

/// Renders a typed Nushell `export extern` module from a compiled `usage-rs` [`Spec`].
#[must_use]
pub fn render_nushell_externs(spec: &Spec<'_>) -> String {
    let model = CliModel::from_usage_spec(spec);
    render_nushell_module(&model)
}

/// Synthesizes parameterized [`WarpWorkflow`] entries for every visible leaf subcommand.
#[must_use]
pub fn workflows_from_spec(spec: &Spec<'_>) -> Vec<WarpWorkflow> {
    let model = CliModel::from_usage_spec(spec);
    synthesize_workflows(&model)
}

/// Renders IDE-style completions for `target` directly from a Usage KDL string (`.usage.kdl`).
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::InvalidKdl`] if `kdl` is not a valid Usage KDL spec.
#[cfg(feature = "kdl")]
pub fn render_from_kdl(kdl: &str, target: IdeTarget) -> Result<String, UsageIdeCompletionsError> {
    render_from_kdl_for_bin(kdl, None, target)
}

/// Renders IDE-style completions for `target` from a Usage KDL string, optionally overriding
/// the CLI binary name when the spec omits `bin` or declares another name.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::InvalidKdl`] if `kdl` is not a valid Usage KDL spec.
#[cfg(feature = "kdl")]
pub fn render_from_kdl_for_bin(
    kdl: &str,
    bin_name: Option<&str>,
    target: IdeTarget,
) -> Result<String, UsageIdeCompletionsError> {
    let mut parsed: usage::Spec = kdl.parse().map_err(KdlParseError)?;
    if let Some(explicit) = bin_name.map(str::trim).filter(|name| !name.is_empty()) {
        explicit.clone_into(&mut parsed.bin);
    }
    let model = CliModel::from_kdl_spec(parsed);
    Ok(render_model(&model, target))
}

pub(crate) fn render_model(model: &CliModel, target: IdeTarget) -> String {
    match target {
        IdeTarget::Warp => render_fig_ts(model, FigOptions::for_dialect(FigDialect::Warp)),
        IdeTarget::Inshellisense => {
            render_fig_ts(model, FigOptions::for_dialect(FigDialect::Inshellisense))
        }
        IdeTarget::InshellisenseJson => {
            let val = render_fig_json(model);
            let mut text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_owned());
            text.push('\n');
            text
        }
        IdeTarget::Carapace => render_carapace_yaml(model),
        IdeTarget::Nushell => render_nushell_module(model),
        IdeTarget::WarpWorkflows => render_warp_workflows_yaml(&synthesize_workflows(model)),
        IdeTarget::Fig => render_fig_ts(model, FigOptions::for_dialect(FigDialect::Fig)),
    }
}
