//! Completion target identifiers, shell identifiers, and standard install path resolution.

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::error::UsageIdeCompletionsError;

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

    /// Resolves the standard install path for `bin_name` under an explicit `home` directory
    /// and optional `XDG_CONFIG_HOME` override.
    ///
    /// Mapping by target:
    /// - [`Self::Warp`] / [`Self::Fig`]: `<home>/.fig/autocomplete/src/<bin>.ts`
    /// - [`Self::WarpWorkflows`][]: `<home>/.warp/workflows/<bin>.yaml`
    /// - [`Self::Inshellisense`][]: `<home>/.inshellisense/specs/<bin>.ts`
    /// - [`Self::InshellisenseJson`][]: `<home>/.inshellisense/specs/<bin>.json`
    /// - [`Self::Carapace`]: `<xdg_config or home/.config>/carapace/specs/<bin>.yaml`
    /// - [`Self::Nushell`]: `<xdg_config or home/.config>/nushell/completions/<bin>.nu`
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::InvalidBinaryName`] if `bin_name` is empty,
    /// has leading or trailing whitespace, equals `.`, or contains `/`, `\`, `..`, or NUL.
    pub fn install_path_in(
        self,
        bin_name: &str,
        home: &Path,
        xdg_config: Option<&Path>,
    ) -> Result<PathBuf, UsageIdeCompletionsError> {
        validate_bin_name(bin_name)?;
        let filename = format!("{bin_name}.{}", self.file_extension());
        let path = match self {
            Self::Warp | Self::Fig => home
                .join(".fig")
                .join("autocomplete")
                .join("src")
                .join(filename),
            Self::WarpWorkflows => home.join(".warp").join("workflows").join(filename),
            Self::Inshellisense | Self::InshellisenseJson => {
                home.join(".inshellisense").join("specs").join(filename)
            }
            Self::Carapace => resolve_config_root(home, xdg_config)
                .join("carapace")
                .join("specs")
                .join(filename),
            Self::Nushell => resolve_config_root(home, xdg_config)
                .join("nushell")
                .join("completions")
                .join(filename),
        };
        Ok(path)
    }

    /// Resolves the standard install path for `bin_name` using `HOME` (or `USERPROFILE`)
    /// and `XDG_CONFIG_HOME` from the current process environment.
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::InvalidBinaryName`] if `bin_name` is invalid, or
    /// [`UsageIdeCompletionsError::MissingHomeDir`] if neither `HOME` nor `USERPROFILE` is set.
    pub fn install_path(self, bin_name: &str) -> Result<PathBuf, UsageIdeCompletionsError> {
        validate_bin_name(bin_name)?;
        let home = env_home_dir().ok_or(UsageIdeCompletionsError::MissingHomeDir)?;
        let xdg_config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|val| !val.is_empty())
            .map(PathBuf::from);
        self.install_path_in(bin_name, &home, xdg_config.as_deref())
    }
}

fn validate_bin_name(bin_name: &str) -> Result<(), UsageIdeCompletionsError> {
    let trimmed = bin_name.trim();
    if trimmed.is_empty()
        || trimmed != bin_name
        || bin_name == "."
        || bin_name.contains("..")
        || bin_name.contains(['/', '\\', '\0'])
    {
        return Err(UsageIdeCompletionsError::InvalidBinaryName(
            bin_name.to_owned(),
        ));
    }
    Ok(())
}

fn resolve_config_root(home: &Path, xdg_config: Option<&Path>) -> PathBuf {
    match xdg_config {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => home.join(".config"),
    }
}

fn env_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|val| !val.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|val| !val.is_empty()))
        .map(PathBuf::from)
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

/// Native shell targets supported by the `usage` CLI (`usage generate completion`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum UsageShell {
    /// GNU Bash (`usage generate completion bash`).
    Bash,
    /// Zsh (`usage generate completion zsh`).
    Zsh,
    /// Fish (`usage generate completion fish`).
    Fish,
    /// Nushell dynamic `usage complete-word` shim (`usage generate completion nu`).
    Nu,
    /// PowerShell (`usage generate completion powershell`).
    PowerShell,
    /// Elvish (`usage generate completion elvish`).
    Elvish,
}

impl UsageShell {
    /// Every shell supported by `usage generate completion`.
    pub const ALL: &'static [Self] = &[
        Self::Bash,
        Self::Zsh,
        Self::Fish,
        Self::Nu,
        Self::PowerShell,
        Self::Elvish,
    ];

    /// Parses a `usage` shell name (case-insensitive, accepts `pwsh` / `ps1` and `elv` aliases).
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::UnknownCompletionTarget`] if `name` is not recognized.
    pub fn parse(name: &str) -> Result<Self, UsageIdeCompletionsError> {
        name.parse()
    }

    /// Canonical shell identifier passed to `usage generate completion <SHELL>`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::Fish => "fish",
            Self::Nu => "nu",
            Self::PowerShell => "powershell",
            Self::Elvish => "elvish",
        }
    }
}

impl fmt::Display for UsageShell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for UsageShell {
    type Err = UsageIdeCompletionsError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bash" => Ok(Self::Bash),
            "zsh" => Ok(Self::Zsh),
            "fish" => Ok(Self::Fish),
            "nu" | "nushell" => Ok(Self::Nu),
            "powershell" | "pwsh" | "ps1" => Ok(Self::PowerShell),
            "elvish" | "elv" => Ok(Self::Elvish),
            other => Err(UsageIdeCompletionsError::UnknownCompletionTarget(
                other.to_owned(),
            )),
        }
    }
}

/// Unified completion target accepted by `generate completion` for IDE formats, `usage` shells,
/// and raw Usage KDL emission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CompletionTarget {
    /// IDE-style completion rendered directly by `usage-ide-completions`.
    Ide(IdeTarget),
    /// Shell completion delegated to the `usage` CLI (`usage generate completion`).
    UsageShell(UsageShell),
    /// Usage KDL specification output (`.usage.kdl`).
    UsageKdl,
}

impl CompletionTarget {
    /// Parses an [`IdeTarget`], [`UsageShell`], or Usage KDL (`kdl` / `usage-kdl`) name (case-insensitive).
    ///
    /// Note that `nushell` and `nu` resolve to [`Self::Ide`] with [`IdeTarget::Nushell`] by default
    /// so typed `export extern` modules remain the native format; pass `--via-usage` (or call
    /// [`Self::into_usage_shell`]) to delegate Nushell to `usage generate completion nu`.
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::UnknownCompletionTarget`] if `name` is not recognized.
    pub fn parse(name: &str) -> Result<Self, UsageIdeCompletionsError> {
        name.parse()
    }

    /// Canonical identifier for this target.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ide(target) => target.as_str(),
            Self::UsageShell(shell) => shell.as_str(),
            Self::UsageKdl => "kdl",
        }
    }

    /// Converts this target into a [`UsageShell`] suitable for `usage generate completion`.
    ///
    /// [`IdeTarget::Nushell`] maps to [`UsageShell::Nu`]; other targets return an error.
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::UnsupportedViaUsageTarget`] for non-Nushell IDE targets,
    /// or [`UsageIdeCompletionsError::UnsupportedTargetOperation`] for [`Self::UsageKdl`].
    pub fn into_usage_shell(self) -> Result<UsageShell, UsageIdeCompletionsError> {
        match self {
            Self::UsageShell(shell) => Ok(shell),
            Self::Ide(IdeTarget::Nushell) => Ok(UsageShell::Nu),
            Self::Ide(other) => Err(UsageIdeCompletionsError::UnsupportedViaUsageTarget(
                other.as_str().to_owned(),
            )),
            Self::UsageKdl => Err(UsageIdeCompletionsError::UnsupportedTargetOperation {
                target: self.as_str().to_owned(),
                operation: "--via-usage",
            }),
        }
    }
}

impl From<IdeTarget> for CompletionTarget {
    fn from(target: IdeTarget) -> Self {
        Self::Ide(target)
    }
}

impl From<UsageShell> for CompletionTarget {
    fn from(shell: UsageShell) -> Self {
        Self::UsageShell(shell)
    }
}

impl fmt::Display for CompletionTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CompletionTarget {
    type Err = UsageIdeCompletionsError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let normalized = s.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "kdl" | "usage-kdl" => Ok(Self::UsageKdl),
            "bash" => Ok(Self::UsageShell(UsageShell::Bash)),
            "zsh" => Ok(Self::UsageShell(UsageShell::Zsh)),
            "fish" => Ok(Self::UsageShell(UsageShell::Fish)),
            "powershell" | "pwsh" | "ps1" => Ok(Self::UsageShell(UsageShell::PowerShell)),
            "elvish" | "elv" => Ok(Self::UsageShell(UsageShell::Elvish)),
            _ => normalized
                .parse::<IdeTarget>()
                .map(Self::Ide)
                .map_err(|_| UsageIdeCompletionsError::UnknownCompletionTarget(normalized)),
        }
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<IdeTarget>();
    assert_send_sync::<UsageShell>();
    assert_send_sync::<CompletionTarget>();
};
