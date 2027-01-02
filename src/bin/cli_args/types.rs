//! Typed CLI request and option structures shared by argument sub-parsers.

use std::path::{Path, PathBuf};

use usage_ide_completions::{
    CompletionTarget, DelegationMode, IdeTarget, OverwritePolicy, SpecDiscoveryMode,
    UsageIdeCompletionsError,
};

use crate::CliError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WrapperIdentity {
    Standalone,
    UsageAlias,
}

impl WrapperIdentity {
    pub(crate) fn detect_from_argv0(argv0: Option<&str>) -> Self {
        let Some(raw) = argv0 else {
            return Self::Standalone;
        };
        let stem = Path::new(raw)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if stem.eq_ignore_ascii_case("usage") {
            Self::UsageAlias
        } else {
            Self::Standalone
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TopLevelTarget {
    Ide(IdeTarget),
    UsageKdl,
}

impl TopLevelTarget {
    pub(super) fn parse(raw: &str) -> Result<Self, UsageIdeCompletionsError> {
        let normalized = raw.trim().to_ascii_lowercase();
        if matches!(normalized.as_str(), "kdl" | "usage-kdl") {
            Ok(Self::UsageKdl)
        } else {
            IdeTarget::parse(&normalized).map(Self::Ide)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InputSource {
    Stdin,
    File(PathBuf),
    App {
        program: String,
        spec_args: Option<Vec<String>>,
        discovery_mode: SpecDiscoveryMode,
        max_depth: Option<usize>,
    },
    UsageCmd(String),
    Script(PathBuf),
    HelpApp {
        program: String,
        max_depth: Option<usize>,
    },
    HelpFile(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OutputDestination {
    Stdout,
    File(PathBuf),
    Install(OverwritePolicy),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RenderRequest {
    pub(crate) target: TopLevelTarget,
    pub(crate) input: InputSource,
    pub(crate) output: OutputDestination,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum GenerateSpecInput {
    File(PathBuf),
    Stdin,
    UsageCmd {
        command: String,
        cache_key: Option<String>,
    },
    HelpFile(PathBuf),
    HelpApp {
        program: Option<String>,
        max_depth: Option<usize>,
    },
    AutoProbe {
        discovery_mode: SpecDiscoveryMode,
        max_depth: Option<usize>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct GenerateCliRequest {
    pub(crate) target: CompletionTarget,
    pub(crate) bin_name: String,
    pub(crate) source: GenerateSpecInput,
    pub(crate) usage_bin: Option<String>,
    pub(crate) delegation: DelegationMode,
    pub(crate) output: OutputDestination,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AutoInstallCliRequest {
    pub(crate) target: CompletionTarget,
    pub(crate) bins: Vec<String>,
    pub(crate) discovery_mode: SpecDiscoveryMode,
    pub(crate) help_max_depth: Option<usize>,
    pub(crate) usage_bin: Option<String>,
    pub(crate) delegation: DelegationMode,
    pub(crate) overwrite: OverwritePolicy,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CliAction {
    Help(&'static str),
    Version,
    ListTargets,
    Render(RenderRequest),
    GenerateCompletion(GenerateCliRequest),
    AutoInstall(AutoInstallCliRequest),
    Passthrough {
        usage_bin: Option<String>,
        args: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ArgMode {
    Normal,
    PositionalOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OutputMode {
    Default,
    Install,
}

pub(super) struct OutputOptions {
    pub(super) out_path: Option<PathBuf>,
    pub(super) mode: OutputMode,
    pub(super) overwrite: OverwritePolicy,
}

impl OutputOptions {
    pub(super) const fn new() -> Self {
        Self {
            out_path: None,
            mode: OutputMode::Default,
            overwrite: OverwritePolicy::PreserveForeign,
        }
    }

    pub(super) fn finalize(self) -> Result<OutputDestination, CliError> {
        match (self.mode, self.out_path, self.overwrite) {
            (OutputMode::Install, Some(_), _) => Err(CliError::ConflictingOutput),
            (OutputMode::Default, _, OverwritePolicy::Force) => Err(CliError::ForceRequiresInstall),
            (OutputMode::Install, None, policy) => Ok(OutputDestination::Install(policy)),
            (OutputMode::Default, Some(path), OverwritePolicy::PreserveForeign) => {
                Ok(OutputDestination::File(path))
            }
            (OutputMode::Default, None, OverwritePolicy::PreserveForeign) => {
                Ok(OutputDestination::Stdout)
            }
        }
    }
}
