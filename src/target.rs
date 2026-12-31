//! Completion target identifiers and library error types.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// Target IDE-style terminal completion format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum IdeTarget {
    /// Warp Terminal `withfig/autocomplete` (`Fig.Spec`) TypeScript completion module.
    #[default]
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
    /// Fig itself was acquired by AWS (`CodeWhisperer` / Amazon Q Developer CLI / Kiro CLI) and is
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
pub struct KdlParseError(#[source] pub(crate) usage::error::UsageErr);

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

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<IdeTarget>();
    assert_send_sync::<UsageIdeCompletionsError>();
    #[cfg(feature = "kdl")]
    assert_send_sync::<KdlParseError>();
};
