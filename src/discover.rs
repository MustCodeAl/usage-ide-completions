//! Discovery and rendering of Usage specs from installed CLI apps and `#USAGE` scripts.

use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

use crate::error::{KdlParseError, ProbeFailure, UsageIdeCompletionsError};
use crate::model::CliModel;
use crate::probe::{AbortProbing, ProbeStep, run_probe};
use crate::target::IdeTarget;

/// Default per-probe execution timeout (10 seconds).
pub const DEFAULT_PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Default CLI argument probes tried in order when discovering a Usage spec from a binary.
///
/// Tries `usage-rs 8`'s canonical `__usage_spec__` endpoint first before falling back to
/// `usage`, `--usage-spec`, `completions usage`, `completion usage`, and `generate usage`.
pub const DEFAULT_PROBE_COMMANDS: &[&[&str]] = &[
    &["__usage_spec__"],
    &["usage"],
    &["--usage-spec"],
    &["completions", "usage"],
    &["completion", "usage"],
    &["generate", "usage"],
];

/// Options controlling how [`discover_app_spec_with`] and [`render_from_app_with`] probe a CLI binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDiscoveryOptions {
    probe_commands: Vec<Vec<String>>,
    bin_name_override: Option<String>,
    timeout: Duration,
}

impl Default for AppDiscoveryOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl AppDiscoveryOptions {
    /// Creates options populated with [`DEFAULT_PROBE_COMMANDS`] and [`DEFAULT_PROBE_TIMEOUT`].
    #[must_use]
    pub fn new() -> Self {
        let probe_commands = DEFAULT_PROBE_COMMANDS
            .iter()
            .map(|probe| probe.iter().map(|arg| (*arg).to_owned()).collect())
            .collect();
        Self {
            probe_commands,
            bin_name_override: None,
            timeout: DEFAULT_PROBE_TIMEOUT,
        }
    }

    /// Replaces the probe sequence with a single explicit argument list, skipping fallback probes.
    #[must_use]
    pub fn with_spec_args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let probe: Vec<String> = args.into_iter().map(Into::into).collect();
        self.probe_commands = vec![probe];
        self
    }

    /// Replaces the ordered list of probe command argument vectors tried against the executable.
    #[must_use]
    pub fn with_probe_commands<I, P, S>(mut self, probes: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.probe_commands = probes
            .into_iter()
            .map(|probe| probe.into_iter().map(Into::into).collect())
            .collect();
        self
    }

    /// Overrides the binary name used in the discovered spec and rendered completion output.
    #[must_use]
    pub fn with_bin_name(mut self, bin_name: impl Into<String>) -> Self {
        self.bin_name_override = Some(bin_name.into());
        self
    }

    /// Sets the maximum duration allowed for each probe subprocess before it is terminated.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Returns the ordered list of probe argument vectors.
    #[must_use]
    pub fn probe_commands(&self) -> &[Vec<String>] {
        &self.probe_commands
    }

    /// Returns the explicit binary name override, if set.
    #[must_use]
    pub fn bin_name_override(&self) -> Option<&str> {
        self.bin_name_override.as_deref()
    }

    /// Returns the per-probe execution timeout.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }
}

/// Usage specification discovered from an installed CLI app, `#USAGE` script, or KDL text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredSpec {
    /// Resolved executable name for the target CLI.
    pub bin_name: String,
    /// Probe arguments that produced this spec (empty for direct script or KDL inputs).
    pub probe_used: Vec<String>,
    /// Usage KDL document returned by the app or extracted from the script.
    pub raw_kdl: String,
}

impl DiscoveredSpec {
    /// Parses a Usage KDL string directly into a [`DiscoveredSpec`].
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::InvalidKdl`] if `kdl` is not a valid Usage KDL spec.
    pub fn from_kdl(kdl: &str) -> Result<Self, UsageIdeCompletionsError> {
        let parsed: usage::Spec = kdl.parse().map_err(KdlParseError)?;
        let bin_name = resolve_spec_bin_name(&parsed, None, None);
        Ok(Self {
            bin_name,
            probe_used: Vec::new(),
            raw_kdl: kdl.to_owned(),
        })
    }

    /// Renders this discovered specification into the requested [`IdeTarget`] format.
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::InvalidKdl`] if `raw_kdl` is not a valid Usage KDL spec.
    pub fn render(
        &self,
        target: IdeTarget,
    ) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
        let mut parsed: usage::Spec = self.raw_kdl.parse().map_err(KdlParseError)?;
        if !self.bin_name.trim().is_empty() {
            parsed.bin.clone_from(&self.bin_name);
        }
        let model = CliModel::from_kdl_spec(parsed);
        let content = crate::render_model(&model, target);
        Ok(RenderedAppCompletion {
            bin_name: self.bin_name.clone(),
            probe_used: self.probe_used.clone(),
            target,
            content,
        })
    }
}

/// Rendered IDE completion output produced from a CLI app, `#USAGE` script, or KDL spec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedAppCompletion {
    /// Resolved executable name for the target CLI.
    pub bin_name: String,
    /// Probe arguments that produced the source spec (empty for direct script or KDL inputs).
    pub probe_used: Vec<String>,
    /// Target IDE completion format that was rendered.
    pub target: IdeTarget,
    /// Rendered completion specification content.
    pub content: String,
}

/// Probes an installed `usage`-powered CLI binary using [`AppDiscoveryOptions::default`] and
/// returns the first valid Usage KDL spec it emits.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::AppDiscoveryFailed`] if the binary cannot be executed or
/// none of the configured probes exit with status 0 and valid Usage KDL output.
pub fn discover_app_spec(
    program: impl AsRef<OsStr>,
) -> Result<DiscoveredSpec, UsageIdeCompletionsError> {
    discover_app_spec_with(program, &AppDiscoveryOptions::default())
}

/// Probes an installed `usage`-powered CLI binary with custom [`AppDiscoveryOptions`].
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::AppDiscoveryFailed`] if the binary cannot be executed or
/// none of the configured probes exit with status 0 and valid Usage KDL output.
pub fn discover_app_spec_with(
    program: impl AsRef<OsStr>,
    options: &AppDiscoveryOptions,
) -> Result<DiscoveredSpec, UsageIdeCompletionsError> {
    let probed = probe_app_spec(program.as_ref(), options)?;
    Ok(DiscoveredSpec {
        bin_name: probed.bin_name,
        probe_used: probed.probe_used,
        raw_kdl: probed.raw_kdl,
    })
}

/// Probes an installed `usage`-powered CLI binary with default options and renders completions
/// for `target`.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::AppDiscoveryFailed`] if no probe returns a valid Usage KDL spec.
pub fn render_from_app(
    program: impl AsRef<OsStr>,
    target: IdeTarget,
) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
    render_from_app_with(program, target, &AppDiscoveryOptions::default())
}

/// Probes an installed `usage`-powered CLI binary with custom [`AppDiscoveryOptions`] and renders
/// completions for `target`.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::AppDiscoveryFailed`] if no probe returns a valid Usage KDL spec.
pub fn render_from_app_with(
    program: impl AsRef<OsStr>,
    target: IdeTarget,
    options: &AppDiscoveryOptions,
) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
    let mut probed = probe_app_spec(program.as_ref(), options)?;
    probed.spec.bin.clone_from(&probed.bin_name);
    let model = CliModel::from_kdl_spec(*probed.spec);
    let content = crate::render_model(&model, target);
    Ok(RenderedAppCompletion {
        bin_name: probed.bin_name,
        probe_used: probed.probe_used,
        target,
        content,
    })
}

/// Extracts a Usage specification from an executable `#USAGE` script or `.usage.kdl` file.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::ScriptSpecFailed`] if reading or parsing `path` fails.
pub fn discover_script_spec(
    path: impl AsRef<Path>,
) -> Result<DiscoveredSpec, UsageIdeCompletionsError> {
    let parsed = parse_script_or_spec_file(path.as_ref())?;
    let bin_name = resolve_spec_bin_name(&parsed, None, None);
    Ok(DiscoveredSpec {
        bin_name,
        probe_used: Vec::new(),
        raw_kdl: parsed.to_string(),
    })
}

/// Extracts a Usage specification from an executable `#USAGE` script or `.usage.kdl` file and
/// renders completions for `target`.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::ScriptSpecFailed`] if reading or parsing `path` fails.
pub fn render_from_script_file(
    path: impl AsRef<Path>,
    target: IdeTarget,
) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
    render_script_file_for_bin(path.as_ref(), None, target)
}

pub(crate) fn render_script_file_for_bin(
    path: &Path,
    bin_name_override: Option<&str>,
    target: IdeTarget,
) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
    let mut parsed = parse_script_or_spec_file(path)?;
    let bin_name = resolve_spec_bin_name(&parsed, bin_name_override, None);
    parsed.bin.clone_from(&bin_name);
    let model = CliModel::from_kdl_spec(parsed);
    let content = crate::render_model(&model, target);
    Ok(RenderedAppCompletion {
        bin_name,
        probe_used: Vec::new(),
        target,
        content,
    })
}

struct ProbedAppSpec {
    spec: Box<usage::Spec>,
    bin_name: String,
    probe_used: Vec<String>,
    raw_kdl: String,
}

fn probe_app_spec(
    program: &OsStr,
    options: &AppDiscoveryOptions,
) -> Result<ProbedAppSpec, UsageIdeCompletionsError> {
    let mut attempts = Vec::with_capacity(options.probe_commands.len());

    for probe_args in &options.probe_commands {
        match run_probe(program, probe_args, options.timeout) {
            ProbeStep::Matched { spec, raw_kdl } => {
                let bin_name =
                    resolve_spec_bin_name(&spec, options.bin_name_override(), Some(program));
                return Ok(ProbedAppSpec {
                    spec,
                    bin_name,
                    probe_used: probe_args.clone(),
                    raw_kdl,
                });
            }
            ProbeStep::Failed {
                reason,
                abort_remaining,
            } => {
                attempts.push(ProbeFailure {
                    args: probe_args.clone(),
                    reason,
                });
                if abort_remaining == AbortProbing::Stop {
                    break;
                }
            }
        }
    }

    Err(UsageIdeCompletionsError::AppDiscoveryFailed {
        program: program.to_string_lossy().into_owned(),
        attempts,
    })
}

fn parse_script_or_spec_file(path: &Path) -> Result<usage::Spec, UsageIdeCompletionsError> {
    match usage::Spec::parse_file(path) {
        Ok(spec) => Ok(spec),
        Err(primary_err) => {
            // Fall back to comment extraction for shebang-less scripts declaring USAGE headers.
            if let Ok(contents) = std::fs::read_to_string(path)
                && !contents.starts_with("#!")
                && has_usage_comment_header(&contents)
            {
                return usage::Spec::parse_script(path).map_err(|err| {
                    UsageIdeCompletionsError::ScriptSpecFailed {
                        path: path.to_path_buf(),
                        source: KdlParseError(err),
                    }
                });
            }
            Err(UsageIdeCompletionsError::ScriptSpecFailed {
                path: path.to_path_buf(),
                source: KdlParseError(primary_err),
            })
        }
    }
}

fn has_usage_comment_header(contents: &str) -> bool {
    contents.lines().any(|line| {
        let rest = line
            .strip_prefix('#')
            .or_else(|| line.strip_prefix("//"))
            .or_else(|| line.strip_prefix("::"));
        rest.is_some_and(|after| {
            after.starts_with("USAGE")
                || after.starts_with("[USAGE]")
                || after.starts_with(" [USAGE]")
        })
    })
}

fn resolve_spec_bin_name(
    spec: &usage::Spec,
    bin_name_override: Option<&str>,
    fallback_program: Option<&OsStr>,
) -> String {
    if let Some(explicit) = bin_name_override.map(str::trim).filter(|s| !s.is_empty()) {
        return explicit.to_owned();
    }
    if !spec.bin.trim().is_empty() {
        return spec.bin.trim().to_owned();
    }
    if let Some(basename) = fallback_program.and_then(program_basename) {
        return basename;
    }
    if !spec.name.trim().is_empty() {
        return spec.name.trim().to_owned();
    }
    if !spec.cmd.name.trim().is_empty() {
        return spec.cmd.name.trim().to_owned();
    }
    "cli".to_owned()
}

fn program_basename(program: &OsStr) -> Option<String> {
    let name = Path::new(program).file_name()?.to_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let stem = strip_windows_exe_suffix(name);
    if stem.is_empty() {
        return None;
    }
    Some(stem.to_owned())
}

fn strip_windows_exe_suffix(name: &str) -> &str {
    for suffix in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(split_idx) = name.len().checked_sub(suffix.len())
            && split_idx > 0
            && let Some((head, tail)) = name.split_at_checked(split_idx)
            && tail.eq_ignore_ascii_case(suffix)
        {
            return head;
        }
    }
    name
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<AppDiscoveryOptions>();
    assert_send_sync::<DiscoveredSpec>();
    assert_send_sync::<RenderedAppCompletion>();
};
