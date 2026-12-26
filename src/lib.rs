//! Generate IDE-style terminal completions directly from [`usage_rs`] CLIs or `.usage.kdl` specs.
//!
//! Supported targets via [`IdeTarget`]:
//! - **Warp Terminal** ([`IdeTarget::Warp`] `withfig/autocomplete` `Fig.Spec` TypeScript + [`IdeTarget::WarpWorkflows`] `~/.warp/workflows/<bin>.yaml`)
//! - **Microsoft Inshellisense** ([`IdeTarget::Inshellisense`] `withfig/autocomplete` `Fig.Spec` TypeScript and [`IdeTarget::InshellisenseJson`] pure JSON)
//! - **Carapace** ([`IdeTarget::Carapace`] `carapace-spec` YAML for Bash, Zsh, Fish, Nushell, PowerShell, Elvish, Oil, Xonsh, and Cmd)
//! - **Nushell** ([`IdeTarget::Nushell`] typed `export extern` definitions with custom choice completers)
//! - **Generic `withfig/autocomplete` `Fig.Spec`** ([`IdeTarget::Fig`], the open-source MIT format originated by Fig before its AWS CodeWhisperer / Amazon Q Developer CLI / Kiro CLI transition, consumed today by Warp Terminal, Microsoft Inshellisense, and community runtimes)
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
mod model;
mod nushell;
mod warp_workflows;

use std::fmt;
use std::str::FromStr;

use serde_json::Value;
use thiserror::Error;
use usage_rs::spec::Spec;

pub use crate::fig::{FigDialect, FigOptions, HeaderComment, ModuleExport};
pub use crate::warp_workflows::{WarpWorkflow, WarpWorkflowArg, render_warp_workflows_yaml};

use crate::carapace::render_carapace_yaml;
use crate::fig::{render_fig_json, render_fig_ts};
use crate::model::CliModel;
use crate::nushell::render_nushell_module;
use crate::warp_workflows::synthesize_workflows;

/// Target IDE-style terminal completion format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IdeTarget {
    /// Warp Terminal `withfig/autocomplete` (`Fig.Spec`) TypeScript completion module.
    Warp,
    /// Microsoft Inshellisense `withfig/autocomplete` (`Fig.Spec`) TypeScript module with `@withfig/autocomplete-types`.
    Inshellisense,
    /// Pure JSON `withfig/autocomplete` (`Fig.Spec`) object for Inshellisense and runtime tooling.
    InshellisenseJson,
    /// Carapace YAML spec (`carapace-spec`) for interactive menus across all major shells.
    Carapace,
    /// Typed Nushell `export extern` definitions with custom choice completers.
    Nushell,
    /// Parameterized Warp Terminal Workflows YAML (`~/.warp/workflows/<bin>.yaml`).
    WarpWorkflows,
    /// Generic open-source `withfig/autocomplete` (`Fig.Spec`) TypeScript module.
    ///
    /// Fig itself was acquired by AWS (CodeWhisperer / Amazon Q Developer CLI / Kiro CLI) and is
    /// no longer a standalone terminal; the open-source `withfig/autocomplete` schema continues to
    /// be consumed by Warp Terminal, Microsoft Inshellisense, and community runtimes.
    Fig,
}

impl IdeTarget {
    /// Every supported completion target in canonical display order.
    pub const ALL: &'static [Self] = &[
        Self::Warp,
        Self::Inshellisense,
        Self::InshellisenseJson,
        Self::Carapace,
        Self::Nushell,
        Self::WarpWorkflows,
        Self::Fig,
    ];

    /// Parses a target name (case-insensitive, accepts common aliases such as `nu` or `fig-json`).
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::UnknownTarget`] if `name` is not recognized.
    pub fn parse(name: &str) -> Result<Self, UsageIdeCompletionsError> {
        name.parse()
    }

    /// Canonical CLI identifier for this target.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warp => "warp",
            Self::Inshellisense => "inshellisense",
            Self::InshellisenseJson => "inshellisense-json",
            Self::Carapace => "carapace",
            Self::Nushell => "nushell",
            Self::WarpWorkflows => "warp-workflows",
            Self::Fig => "fig",
        }
    }

    /// Suggested default filename extension for this target (`ts`, `json`, `yaml`, or `nu`).
    #[must_use]
    pub const fn file_extension(self) -> &'static str {
        match self {
            Self::Warp | Self::Inshellisense | Self::Fig => "ts",
            Self::InshellisenseJson => "json",
            Self::Carapace | Self::WarpWorkflows => "yaml",
            Self::Nushell => "nu",
        }
    }
}

impl fmt::Display for IdeTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for IdeTarget {
    type Err = UsageIdeCompletionsError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "warp" | "warp-fig" => Ok(Self::Warp),
            "inshellisense" | "inshellisense-ts" => Ok(Self::Inshellisense),
            "inshellisense-json" | "fig-json" | "json" => Ok(Self::InshellisenseJson),
            "carapace" | "carapace-yaml" => Ok(Self::Carapace),
            "nushell" | "nu" => Ok(Self::Nushell),
            "warp-workflows" | "warp-yaml" | "workflows" => Ok(Self::WarpWorkflows),
            "fig" | "withfig" => Ok(Self::Fig),
            other => Err(UsageIdeCompletionsError::UnknownTarget(other.to_owned())),
        }
    }
}

/// Opaque error returned when parsing a `.usage.kdl` specification fails.
#[cfg(feature = "kdl")]
#[derive(Debug, Error)]
#[error("{0}")]
pub struct KdlParseError(#[source] usage::error::UsageErr);

/// Errors returned by `usage-ide-completions`.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum UsageIdeCompletionsError {
    /// An unrecognized completion target string was passed to [`IdeTarget::parse`].
    #[error(
        "unknown IDE completion target '{0}' (expected: warp, inshellisense, inshellisense-json, carapace, nushell, warp-workflows, fig)"
    )]
    UnknownTarget(String),
    /// Parsing a Usage KDL specification failed (requires the `kdl` feature).
    #[cfg(feature = "kdl")]
    #[error("failed to parse Usage KDL specification: {0}")]
    InvalidKdl(#[from] KdlParseError),
}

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
