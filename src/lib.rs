//! Generate IDE-style terminal completions directly from [`usage_rs`] CLIs or `.usage.kdl` specs.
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

mod carapace;
mod fig;
mod format;
mod model;
mod nushell;
mod target;
mod warp_workflows;

use serde_json::Value;
use usage_rs::spec::Spec;

pub use crate::fig::{FigDialect, FigOptions, HeaderComment, ModuleExport};
#[cfg(feature = "kdl")]
pub use crate::target::KdlParseError;
pub use crate::target::{IdeTarget, UsageIdeCompletionsError};
pub use crate::warp_workflows::{WarpWorkflow, WarpWorkflowArg, render_warp_workflows_yaml};

use crate::carapace::render_carapace_yaml;
use crate::fig::{render_fig_json, render_fig_ts};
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
    let parsed: usage::Spec = kdl.parse().map_err(KdlParseError)?;
    let model = CliModel::from_kdl_spec(&parsed);
    Ok(render_model(&model, target))
}

fn render_model(model: &CliModel, target: IdeTarget) -> String {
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
