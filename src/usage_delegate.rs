//! External `usage` CLI delegation for native shell completions (`usage generate completion`).

use std::ffi::OsString;
use std::time::Duration;

use crate::auto_discover::{SpecDiscoveryMode, discover_app_spec_with_mode, fallback_note};
use crate::discover::{AppDiscoveryOptions, DEFAULT_PROBE_TIMEOUT};
use crate::error::UsageIdeCompletionsError;
use crate::help_discover::HelpDiscoverOptions;
use crate::install::OverwritePolicy;
use crate::probe::{
    CaptureLimit, CommandRunError, CommandSpec, MAX_STDOUT_BYTES, format_exit_failure,
    run_command_captured,
};
use crate::target::{CompletionTarget, UsageShell};
use crate::usage_cli::{
    CompletionSpecSource, DEFAULT_USAGE_BIN, GeneratedCompletion, USAGE_BIN_ENV_VAR,
    resolve_default_usage_bin,
};
use crate::usage_passthrough::{UsagePassthroughOptions, resolve_real_usage_binary};

/// Delivery mode for [`delegate_usage_cli_completion`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UsageCliDelivery {
    /// Capture the generated shell completion script from `usage` stdout.
    #[default]
    CaptureStdout,
    /// Forward `--install` (and `--force` under [`OverwritePolicy::Force`]) to `usage`.
    Install(OverwritePolicy),
}

/// Options for [`delegate_usage_cli_completion`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageCliDelegationOptions {
    usage_bin: String,
    shell: UsageShell,
    bin_name: String,
    source: CompletionSpecSource,
    delivery: UsageCliDelivery,
    discovery_mode: SpecDiscoveryMode,
    help_options: HelpDiscoverOptions,
    timeout: Duration,
}

impl UsageCliDelegationOptions {
    /// Creates delegation options targeting `shell` and `bin_name` with [`resolve_default_usage_bin`].
    #[must_use]
    pub fn new(
        shell: UsageShell,
        bin_name: impl Into<String>,
        source: CompletionSpecSource,
    ) -> Self {
        Self {
            usage_bin: resolve_default_usage_bin(),
            shell,
            bin_name: bin_name.into(),
            source,
            delivery: UsageCliDelivery::CaptureStdout,
            discovery_mode: SpecDiscoveryMode::AutoFallbackToHelp,
            help_options: HelpDiscoverOptions::new(),
            timeout: DEFAULT_PROBE_TIMEOUT,
        }
    }

    /// Sets the `usage` executable invoked by delegation.
    #[must_use]
    pub fn with_usage_bin(mut self, usage_bin: impl Into<String>) -> Self {
        self.usage_bin = usage_bin.into();
        self
    }

    /// Sets whether delegation captures stdout or forwards `--install` / `--force` to `usage`.
    #[must_use]
    pub const fn with_delivery(mut self, delivery: UsageCliDelivery) -> Self {
        self.delivery = delivery;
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

    /// Sets the maximum time allowed for the `usage` subprocess to finish.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Returns the configured `usage` binary name or path.
    #[must_use]
    pub fn usage_bin(&self) -> &str {
        &self.usage_bin
    }

    /// Returns the delegated shell.
    #[must_use]
    pub const fn shell(&self) -> UsageShell {
        self.shell
    }

    /// Returns the CLI binary name passed to `usage generate completion`.
    #[must_use]
    pub fn bin_name(&self) -> &str {
        &self.bin_name
    }

    /// Returns the spec source forwarded to `usage`.
    #[must_use]
    pub fn source(&self) -> &CompletionSpecSource {
        &self.source
    }

    /// Returns the configured delivery mode.
    #[must_use]
    pub const fn delivery(&self) -> UsageCliDelivery {
        self.delivery
    }

    /// Returns the discovery mode used for [`CompletionSpecSource::AutoProbe`].
    #[must_use]
    pub const fn discovery_mode(&self) -> SpecDiscoveryMode {
        self.discovery_mode
    }

    /// Returns the `--help` discovery options used during automatic fallback.
    #[must_use]
    pub const fn help_options(&self) -> &HelpDiscoverOptions {
        &self.help_options
    }

    /// Returns the subprocess timeout.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }
}

/// Delegates shell completion generation to `<usage_bin> generate completion <shell> <bin> ...`.
///
/// When [`CompletionSpecSource::AutoProbe`] is used, probes the target binary for a Usage spec
/// (with automatic `--help` fallback unless configured with [`SpecDiscoveryMode::UsageSpecOnly`])
/// and pipes the discovered `.usage.kdl` to `usage` over stdin (`--file -`).
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::RecursiveUsageBinary`] if resolving `usage` would recurse,
/// [`UsageIdeCompletionsError::AppDiscoveryFailed`] or [`UsageIdeCompletionsError::HelpFileIo`]
/// if spec discovery fails, or [`UsageIdeCompletionsError::UsageCliDelegationFailed`] if `usage`
/// cannot be executed, times out, or exits non-zero.
pub fn delegate_usage_cli_completion(
    options: &UsageCliDelegationOptions,
) -> Result<GeneratedCompletion, UsageIdeCompletionsError> {
    let real_bin = resolve_real_usage_binary(
        &UsagePassthroughOptions::new().with_usage_bin(&options.usage_bin),
    )?;
    let prepared = build_usage_cli_args(options)?;
    let resolved_display = real_bin.display().to_string();
    let env_override = (options.usage_bin != DEFAULT_USAGE_BIN)
        .then_some((USAGE_BIN_ENV_VAR, resolved_display.as_str()));
    let cmd_spec = CommandSpec {
        program: real_bin.as_os_str(),
        args: &prepared.args,
        stdin: prepared.stdin_bytes.as_deref(),
        env: env_override,
        timeout: options.timeout,
    };

    let captured =
        run_command_captured(&cmd_spec).map_err(|err| delegation_run_error(options, err))?;

    if !captured.status.success() {
        return Err(delegation_err(
            options,
            format_exit_failure(captured.status, &captured.stderr.bytes),
        ));
    }
    if captured.stdout.limit == CaptureLimit::Truncated {
        return Err(delegation_err(
            options,
            format!("stdout exceeded maximum size of {MAX_STDOUT_BYTES} bytes"),
        ));
    }

    let content = String::from_utf8(captured.stdout.bytes)
        .map_err(|_| delegation_err(options, "stdout was not valid UTF-8".to_owned()))?;
    let mut notes = prepared.note;
    notes.push_str(&String::from_utf8_lossy(&captured.stderr.bytes));

    Ok(GeneratedCompletion {
        target: CompletionTarget::UsageShell(options.shell),
        bin_name: options.bin_name.clone(),
        content,
        notes,
    })
}

fn delegation_err(options: &UsageCliDelegationOptions, reason: String) -> UsageIdeCompletionsError {
    UsageIdeCompletionsError::UsageCliDelegationFailed {
        usage_bin: options.usage_bin.clone(),
        shell: format!("generate completion {}", options.shell.as_str()),
        reason,
    }
}

fn delegation_run_error(
    options: &UsageCliDelegationOptions,
    err: CommandRunError,
) -> UsageIdeCompletionsError {
    let reason = match err {
        CommandRunError::NotFound(_) => format!(
            "executable '{}' not found on PATH (install usage-cli or pass --usage-bin / set {USAGE_BIN_ENV_VAR})",
            options.usage_bin
        ),
        CommandRunError::PermissionDenied(io_err) | CommandRunError::Spawn(io_err) => {
            format!("failed to spawn executable: {io_err}")
        }
        CommandRunError::TimedOut(limit) => format!("timed out after {}ms", limit.as_millis()),
        CommandRunError::Wait(io_err) => format!("failed waiting for process: {io_err}"),
    };
    delegation_err(options, reason)
}

struct PreparedUsageCliArgs {
    args: Vec<OsString>,
    stdin_bytes: Option<Vec<u8>>,
    note: String,
}

fn build_usage_cli_args(
    options: &UsageCliDelegationOptions,
) -> Result<PreparedUsageCliArgs, UsageIdeCompletionsError> {
    let mut args = vec![
        OsString::from("generate"),
        OsString::from("completion"),
        OsString::from(options.shell.as_str()),
        OsString::from(&options.bin_name),
    ];

    let (stdin_bytes, note) = match &options.source {
        CompletionSpecSource::File(path) => {
            args.push(OsString::from("--file"));
            args.push(path.as_os_str().to_os_string());
            (None, String::new())
        }
        CompletionSpecSource::InlineKdl(kdl) => {
            args.push(OsString::from("--file"));
            args.push(OsString::from("-"));
            (Some(kdl.as_bytes().to_vec()), String::new())
        }
        CompletionSpecSource::UsageCmd { command, cache_key } => {
            args.push(OsString::from("--usage-cmd"));
            args.push(OsString::from(command));
            if let Some(key) = cache_key {
                args.push(OsString::from("--cache-key"));
                args.push(OsString::from(key));
            }
            (None, String::new())
        }
        CompletionSpecSource::HelpFile(path) => {
            let text = crate::help_text::read_help_file(path)?;
            let kdl = crate::help_parse::render_kdl_from_help(&options.bin_name, &text);
            args.push(OsString::from("--file"));
            args.push(OsString::from("-"));
            (Some(kdl.into_bytes()), String::new())
        }
        CompletionSpecSource::HelpApp {
            program,
            options: help_opts,
        } => {
            let mut opts = help_opts.clone().with_timeout(options.timeout);
            if opts.bin_name_override().is_none() && !options.bin_name.trim().is_empty() {
                opts = opts.with_bin_name(&options.bin_name);
            }
            let target_prog = program.as_deref().unwrap_or(&options.bin_name);
            let kdl = crate::help_discover::render_kdl_from_help_app(target_prog, &opts)?;
            args.push(OsString::from("--file"));
            args.push(OsString::from("-"));
            (Some(kdl.raw_kdl.into_bytes()), String::new())
        }
        CompletionSpecSource::AutoProbe => {
            let mut probe_opts = AppDiscoveryOptions::new().with_timeout(options.timeout);
            let mut help_opts = options.help_options.clone().with_timeout(options.timeout);
            let trimmed = options.bin_name.trim();
            if !trimmed.is_empty() && !trimmed.contains(['/', '\\']) {
                probe_opts = probe_opts.with_bin_name(trimmed);
                help_opts = help_opts.with_bin_name(trimmed);
            }
            let discovered = discover_app_spec_with_mode(
                &options.bin_name,
                options.discovery_mode,
                &probe_opts,
                &help_opts,
            )?;
            let note = fallback_note(&discovered);
            if let Some(bin_slot) = args.get_mut(3) {
                *bin_slot = OsString::from(&discovered.spec.bin_name);
            }
            args.push(OsString::from("--file"));
            args.push(OsString::from("-"));
            (Some(discovered.spec.raw_kdl.into_bytes()), note)
        }
    };

    match options.delivery {
        UsageCliDelivery::CaptureStdout => {}
        UsageCliDelivery::Install(OverwritePolicy::PreserveForeign) => {
            args.push(OsString::from("--install"));
        }
        UsageCliDelivery::Install(OverwritePolicy::Force) => {
            args.push(OsString::from("--install"));
            args.push(OsString::from("--force"));
        }
    }

    Ok(PreparedUsageCliArgs {
        args,
        stdin_bytes,
        note,
    })
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<UsageCliDelivery>();
    assert_send_sync::<UsageCliDelegationOptions>();
};
