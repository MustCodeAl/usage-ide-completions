//! `usage generate completion` request model, `--usage-cmd` execution, and unified generation.

use std::path::PathBuf;
use std::time::Duration;

use crate::auto_discover::{
    DiscoveredAppSpec, SpecDiscoveryMode, discover_app_spec_with_mode, fallback_note,
};
use crate::command_spec::UsageCommandSpec;
use crate::discover::{
    AppDiscoveryOptions, DEFAULT_PROBE_TIMEOUT, DiscoveredSpec, RenderedAppCompletion,
    discover_app_spec_with, discover_script_spec, render_from_app_with, render_script_file_for_bin,
};
use crate::error::UsageIdeCompletionsError;
use crate::help_discover::{HelpDiscoverOptions, render_from_help_app, render_kdl_from_help_app};
use crate::help_parse::{render_from_help, render_kdl_from_help};
use crate::help_text::{infer_bin_from_help, read_help_file};
use crate::install::OverwritePolicy;
use crate::target::{CompletionTarget, IdeTarget, UsageShell};
use crate::usage_delegate::{UsageCliDelegationOptions, delegate_usage_cli_completion};

/// Default executable name for delegating native shell completions to `usage`.
pub const DEFAULT_USAGE_BIN: &str = "usage";

/// Environment variable checked for the default `usage` binary path (matching `usage` CLI).
pub const USAGE_BIN_ENV_VAR: &str = "JDX_USAGE_BIN";

/// Resolves the default `usage` executable from `JDX_USAGE_BIN`, falling back to `"usage"`.
#[must_use]
pub fn resolve_default_usage_bin() -> String {
    std::env::var(USAGE_BIN_ENV_VAR)
        .ok()
        .map(|val| val.trim().to_owned())
        .filter(|val| !val.is_empty())
        .unwrap_or_else(|| DEFAULT_USAGE_BIN.to_owned())
}

/// Source from which `generate completion` obtains a CLI's Usage specification.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CompletionSpecSource {
    /// Read a `.usage.kdl` file or `#USAGE` script from disk.
    File(PathBuf),
    /// Use inline Usage KDL text directly (for example from stdin).
    InlineKdl(String),
    /// Run a command that prints Usage KDL to stdout (as in `usage --usage-cmd`).
    UsageCmd {
        /// Command string to run (for example `"mycli --usage-spec"`).
        command: String,
        /// Optional cache key forwarded to `usage generate completion --cache-key`.
        cache_key: Option<String>,
    },
    /// Parse captured CLI `--help` text from a file on disk.
    HelpFile(PathBuf),
    /// Probe a binary's `--help` output recursively within [`HelpDiscoverOptions`].
    HelpApp {
        /// Optional executable path/name to probe instead of `bin_name`.
        program: Option<String>,
        /// Bounded discovery options (`max_depth`, `max_commands`, `timeout`).
        options: HelpDiscoverOptions,
    },
    /// Probe the target binary automatically using native Usage endpoints and (by default)
    /// automatic `--help` fallback for both IDE targets and delegated `usage` shells.
    AutoProbe,
}

/// Controls whether completion generation delegates to the external `usage` CLI binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DelegationMode {
    /// Render IDE targets natively and delegate non-Nushell `usage` shells automatically.
    #[default]
    Auto,
    /// Delegate to `usage generate completion` (also delegates `nushell`/`nu` to `usage`).
    ViaUsageCli,
}

/// Request matching `usage generate completion [FLAGS] <TARGET> <BIN>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerateCompletionRequest {
    target: CompletionTarget,
    bin_name: String,
    source: CompletionSpecSource,
    usage_bin: String,
    delegation: DelegationMode,
    discovery_mode: SpecDiscoveryMode,
    help_options: HelpDiscoverOptions,
    overwrite: OverwritePolicy,
    timeout: Duration,
}

impl GenerateCompletionRequest {
    /// Creates a new completion generation request using [`resolve_default_usage_bin`] and defaults.
    #[must_use]
    pub fn new(
        target: CompletionTarget,
        bin_name: impl Into<String>,
        source: CompletionSpecSource,
    ) -> Self {
        Self {
            target,
            bin_name: bin_name.into(),
            source,
            usage_bin: resolve_default_usage_bin(),
            delegation: DelegationMode::Auto,
            discovery_mode: SpecDiscoveryMode::AutoFallbackToHelp,
            help_options: HelpDiscoverOptions::new(),
            overwrite: OverwritePolicy::PreserveForeign,
            timeout: DEFAULT_PROBE_TIMEOUT,
        }
    }

    /// Sets the `usage` executable invoked when delegating native shell completions.
    #[must_use]
    pub fn with_usage_bin(mut self, usage_bin: impl Into<String>) -> Self {
        self.usage_bin = usage_bin.into();
        self
    }

    /// Controls whether generation delegates to the `usage` CLI binary.
    #[must_use]
    pub const fn with_delegation(mut self, delegation: DelegationMode) -> Self {
        self.delegation = delegation;
        self
    }

    /// Controls whether [`CompletionSpecSource::AutoProbe`] falls back to `--help` discovery.
    #[must_use]
    pub const fn with_discovery_mode(mut self, mode: SpecDiscoveryMode) -> Self {
        self.discovery_mode = mode;
        self
    }

    /// Sets the [`HelpDiscoverOptions`] used when `--help` fallback runs under `AutoProbe`.
    #[must_use]
    pub fn with_help_options(mut self, options: HelpDiscoverOptions) -> Self {
        self.help_options = options;
        self
    }

    /// Sets the foreign-file overwrite policy used during installation.
    #[must_use]
    pub const fn with_overwrite(mut self, overwrite: OverwritePolicy) -> Self {
        self.overwrite = overwrite;
        self
    }

    /// Sets the subprocess execution timeout for `--usage-cmd`, auto-probing, and `usage` delegation.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Returns the requested completion target.
    #[must_use]
    pub const fn target(&self) -> CompletionTarget {
        self.target
    }

    /// Returns the target CLI binary name.
    #[must_use]
    pub fn bin_name(&self) -> &str {
        &self.bin_name
    }

    /// Returns the Usage spec source.
    #[must_use]
    pub fn source(&self) -> &CompletionSpecSource {
        &self.source
    }

    /// Returns the configured `usage` binary name or path.
    #[must_use]
    pub fn usage_bin(&self) -> &str {
        &self.usage_bin
    }

    /// Returns the configured delegation mode.
    #[must_use]
    pub const fn delegation(&self) -> DelegationMode {
        self.delegation
    }

    /// Returns the configured discovery mode for [`CompletionSpecSource::AutoProbe`].
    #[must_use]
    pub const fn discovery_mode(&self) -> SpecDiscoveryMode {
        self.discovery_mode
    }

    /// Returns the `--help` discovery options used during automatic fallback.
    #[must_use]
    pub const fn help_options(&self) -> &HelpDiscoverOptions {
        &self.help_options
    }

    /// Returns the configured install overwrite policy.
    #[must_use]
    pub const fn overwrite(&self) -> OverwritePolicy {
        self.overwrite
    }

    /// Returns the subprocess timeout.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Resolves whether this request delegates to a `usage` CLI shell (`Some`) or renders natively (`None`).
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::UnsupportedViaUsageTarget`] if [`DelegationMode::ViaUsageCli`]
    /// is combined with a non-shell IDE target.
    pub fn resolved_usage_shell(&self) -> Result<Option<UsageShell>, UsageIdeCompletionsError> {
        match (self.delegation, self.target) {
            (DelegationMode::ViaUsageCli, target) => target.into_usage_shell().map(Some),
            (DelegationMode::Auto, CompletionTarget::UsageShell(shell)) => Ok(Some(shell)),
            (DelegationMode::Auto, CompletionTarget::Ide(_) | CompletionTarget::UsageKdl) => {
                Ok(None)
            }
        }
    }
}

/// Output produced by [`generate_completion`] or [`delegate_usage_cli_completion`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedCompletion {
    /// Target format or shell that was generated.
    pub target: CompletionTarget,
    /// Resolved CLI binary name.
    pub bin_name: String,
    /// Rendered completion text (empty when `usage --install` wrote directly to disk).
    pub content: String,
    /// Status notes (fallback notices or stderr captured during `usage` delegation).
    pub notes: String,
}

/// Runs a `--usage-cmd` command string (without invoking a shell), validates its Usage KDL stdout,
/// and renders completions for `target`.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::InvalidUsageCommand`] if `usage_cmd` is empty or has
/// invalid quoting, or [`UsageIdeCompletionsError::AppDiscoveryFailed`] if running the command
/// fails or emits invalid Usage KDL.
pub fn render_from_usage_cmd(
    usage_cmd: &str,
    bin_name: Option<&str>,
    target: IdeTarget,
) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
    render_from_usage_cmd_with_timeout(usage_cmd, bin_name, target, DEFAULT_PROBE_TIMEOUT)
}

fn render_from_usage_cmd_with_timeout(
    usage_cmd: &str,
    bin_name: Option<&str>,
    target: IdeTarget,
    timeout: Duration,
) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
    let cmd = UsageCommandSpec::parse(usage_cmd)?;
    let mut options = AppDiscoveryOptions::new()
        .with_spec_args(cmd.args().iter().cloned())
        .with_timeout(timeout);
    if let Some(explicit) = bin_name.map(str::trim).filter(|name| !name.is_empty()) {
        options = options.with_bin_name(explicit);
    }
    render_from_app_with(cmd.program(), target, &options)
}

/// Generates completion output for any [`GenerateCompletionRequest`] (IDE format, KDL, or `usage` shell).
///
/// # Errors
/// Returns an error if spec loading, probing, KDL parsing, or `usage` CLI delegation fails.
pub fn generate_completion(
    request: &GenerateCompletionRequest,
) -> Result<GeneratedCompletion, UsageIdeCompletionsError> {
    if let Some(shell) = request.resolved_usage_shell()? {
        let opts = UsageCliDelegationOptions::new(shell, &request.bin_name, request.source.clone())
            .with_usage_bin(&request.usage_bin)
            .with_discovery_mode(request.discovery_mode)
            .with_help_options(request.help_options.clone())
            .with_timeout(request.timeout);
        return delegate_usage_cli_completion(&opts);
    }

    let explicit_bin = (!request.bin_name.trim().is_empty()).then_some(request.bin_name.as_str());
    if request.target == CompletionTarget::UsageKdl {
        let (bin_name, content, notes) = generate_kdl_for_request(request, explicit_bin)?;
        return Ok(GeneratedCompletion {
            target: CompletionTarget::UsageKdl,
            bin_name,
            content,
            notes,
        });
    }

    let CompletionTarget::Ide(ide_target) = request.target else {
        return Err(UsageIdeCompletionsError::MissingSpecSource {
            target: request.target.as_str().to_owned(),
        });
    };

    let (bin_name, content, notes) = generate_ide_for_request(request, ide_target, explicit_bin)?;
    Ok(GeneratedCompletion {
        target: CompletionTarget::Ide(ide_target),
        bin_name,
        content,
        notes,
    })
}

fn generate_ide_for_request(
    request: &GenerateCompletionRequest,
    ide_target: IdeTarget,
    explicit_bin: Option<&str>,
) -> Result<(String, String, String), UsageIdeCompletionsError> {
    match &request.source {
        CompletionSpecSource::File(path) => {
            let rendered = render_script_file_for_bin(path, explicit_bin, ide_target)?;
            Ok((rendered.bin_name, rendered.content, String::new()))
        }
        CompletionSpecSource::InlineKdl(kdl) => {
            let content = crate::render_from_kdl_for_bin(kdl, explicit_bin, ide_target)?;
            let bin_name = match explicit_bin {
                Some(explicit) => explicit.trim().to_owned(),
                None => DiscoveredSpec::from_kdl(kdl)?.bin_name,
            };
            Ok((bin_name, content, String::new()))
        }
        CompletionSpecSource::UsageCmd { command, .. } => {
            let rendered = render_from_usage_cmd_with_timeout(
                command,
                explicit_bin,
                ide_target,
                request.timeout,
            )?;
            Ok((rendered.bin_name, rendered.content, String::new()))
        }
        CompletionSpecSource::HelpFile(path) => {
            let text = read_help_file(path)?;
            let bin_name = resolve_help_bin(explicit_bin, &text);
            let content = render_from_help(&bin_name, &text, ide_target);
            Ok((bin_name, content, String::new()))
        }
        CompletionSpecSource::HelpApp { program, options } => {
            let mut opts = options.clone().with_timeout(request.timeout);
            if let Some(explicit) = explicit_bin {
                opts = opts.with_bin_name(explicit);
            }
            let target_prog = program.as_deref().unwrap_or(&request.bin_name);
            let rendered = render_from_help_app(target_prog, ide_target, &opts)?;
            Ok((rendered.bin_name, rendered.content, String::new()))
        }
        CompletionSpecSource::AutoProbe => {
            let discovered = probe_auto_request(request, explicit_bin)?;
            let notes = fallback_note(&discovered);
            let rendered = discovered.render(ide_target)?;
            Ok((rendered.bin_name, rendered.content, notes))
        }
    }
}

fn generate_kdl_for_request(
    request: &GenerateCompletionRequest,
    explicit_bin: Option<&str>,
) -> Result<(String, String, String), UsageIdeCompletionsError> {
    match &request.source {
        CompletionSpecSource::File(path) => {
            let discovered = discover_script_spec(path)?;
            let bin = explicit_bin
                .unwrap_or(&discovered.bin_name)
                .trim()
                .to_owned();
            Ok((bin, discovered.raw_kdl, String::new()))
        }
        CompletionSpecSource::InlineKdl(kdl) => {
            let discovered = DiscoveredSpec::from_kdl(kdl)?;
            let bin = explicit_bin
                .unwrap_or(&discovered.bin_name)
                .trim()
                .to_owned();
            Ok((bin, discovered.raw_kdl, String::new()))
        }
        CompletionSpecSource::UsageCmd { command, .. } => {
            let cmd = UsageCommandSpec::parse(command)?;
            let mut options = AppDiscoveryOptions::new()
                .with_spec_args(cmd.args().iter().cloned())
                .with_timeout(request.timeout);
            if let Some(explicit) = explicit_bin {
                options = options.with_bin_name(explicit);
            }
            let discovered = discover_app_spec_with(cmd.program(), &options)?;
            Ok((discovered.bin_name, discovered.raw_kdl, String::new()))
        }
        CompletionSpecSource::HelpFile(path) => {
            let text = read_help_file(path)?;
            let bin = resolve_help_bin(explicit_bin, &text);
            Ok((
                bin.clone(),
                render_kdl_from_help(&bin, &text),
                String::new(),
            ))
        }
        CompletionSpecSource::HelpApp { program, options } => {
            let mut opts = options.clone().with_timeout(request.timeout);
            if let Some(explicit) = explicit_bin {
                opts = opts.with_bin_name(explicit);
            }
            let target_prog = program.as_deref().unwrap_or(&request.bin_name);
            let discovered = render_kdl_from_help_app(target_prog, &opts)?;
            Ok((discovered.bin_name, discovered.raw_kdl, String::new()))
        }
        CompletionSpecSource::AutoProbe => {
            let discovered = probe_auto_request(request, explicit_bin)?;
            let notes = fallback_note(&discovered);
            Ok((discovered.spec.bin_name, discovered.spec.raw_kdl, notes))
        }
    }
}

fn probe_auto_request(
    request: &GenerateCompletionRequest,
    explicit_bin: Option<&str>,
) -> Result<DiscoveredAppSpec, UsageIdeCompletionsError> {
    let mut probe_opts = AppDiscoveryOptions::new().with_timeout(request.timeout);
    let mut help_opts = request.help_options.clone().with_timeout(request.timeout);
    if let Some(explicit) = explicit_bin
        && !explicit.contains(['/', '\\'])
    {
        probe_opts = probe_opts.with_bin_name(explicit);
        help_opts = help_opts.with_bin_name(explicit);
    }
    discover_app_spec_with_mode(
        &request.bin_name,
        request.discovery_mode,
        &probe_opts,
        &help_opts,
    )
}

fn resolve_help_bin(explicit_bin: Option<&str>, help_text: &str) -> String {
    explicit_bin
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| infer_bin_from_help(help_text))
        .unwrap_or_else(|| "cli".to_owned())
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<CompletionSpecSource>();
    assert_send_sync::<DelegationMode>();
    assert_send_sync::<GenerateCompletionRequest>();
    assert_send_sync::<GeneratedCompletion>();
};
