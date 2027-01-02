//! Bounded recursive `--help` discovery for any installed CLI binary.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use usage::{Spec, SpecCommand, SpecCommandBuilder};

use crate::discover::{DEFAULT_PROBE_TIMEOUT, DiscoveredSpec, RenderedAppCompletion};
use crate::error::UsageIdeCompletionsError;
use crate::help_parse::{ParsedSubcommand, format_spec_kdl, parse_help_page, stamp_full_cmd};
use crate::model::CliModel;
use crate::probe::{CommandRunError, CommandSpec, run_command_captured};
use crate::target::IdeTarget;

/// Default maximum subcommand recursion depth during `--help` probing.
pub const DEFAULT_HELP_MAX_DEPTH: usize = 3;

/// Default maximum number of `--help` probes executed for one CLI tree.
pub const DEFAULT_HELP_MAX_COMMANDS: usize = 64;

/// Options controlling bounded recursive `--help` probing via [`discover_from_help`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpDiscoverOptions {
    max_depth: usize,
    max_commands: usize,
    timeout: Duration,
    bin_name_override: Option<String>,
}

impl Default for HelpDiscoverOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl HelpDiscoverOptions {
    /// Creates options populated with [`DEFAULT_HELP_MAX_DEPTH`], [`DEFAULT_HELP_MAX_COMMANDS`],
    /// and [`DEFAULT_PROBE_TIMEOUT`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            max_depth: DEFAULT_HELP_MAX_DEPTH,
            max_commands: DEFAULT_HELP_MAX_COMMANDS,
            timeout: DEFAULT_PROBE_TIMEOUT,
            bin_name_override: None,
        }
    }

    /// Sets the maximum subcommand nesting depth to probe (`0` probes only the root command).
    #[must_use]
    pub const fn with_max_depth(mut self, max_depth: usize) -> Self {
        self.max_depth = max_depth;
        self
    }

    /// Sets the maximum total number of command `--help` probes executed.
    #[must_use]
    pub const fn with_max_commands(mut self, max_commands: usize) -> Self {
        self.max_commands = max_commands;
        self
    }

    /// Sets the per-probe subprocess timeout.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Overrides the binary name recorded in the generated [`usage::Spec`].
    #[must_use]
    pub fn with_bin_name(mut self, bin_name: impl Into<String>) -> Self {
        self.bin_name_override = Some(bin_name.into());
        self
    }

    /// Returns the maximum subcommand recursion depth.
    #[must_use]
    pub const fn max_depth(&self) -> usize {
        self.max_depth
    }

    /// Returns the maximum total number of command probes.
    #[must_use]
    pub const fn max_commands(&self) -> usize {
        self.max_commands
    }

    /// Returns the per-probe execution timeout.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Returns the explicit binary name override, if set.
    #[must_use]
    pub fn bin_name_override(&self) -> Option<&str> {
        self.bin_name_override.as_deref()
    }
}

/// Probes an installed CLI's `--help` output (falling back to `-h` and `help`) and recursively
/// probes discovered subcommands within the bounds of `options`.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::HelpDiscoveryFailed`] if the binary cannot be executed
/// or produces no help output on `--help`, `-h`, or `help`.
pub fn discover_from_help(
    program: impl AsRef<OsStr>,
    options: &HelpDiscoverOptions,
) -> Result<Spec, UsageIdeCompletionsError> {
    let program = program.as_ref();
    let bin = resolve_help_bin_name(program, options.bin_name_override());
    let (root_help, _probe_used) = probe_root_help(program, options.timeout)?;
    let root_page = parse_help_page(&bin, &root_help);

    let mut budget = ProbeBudget {
        remaining: options.max_commands.saturating_sub(1),
        visited: BTreeSet::new(),
    };

    let mut root_builder = SpecCommandBuilder::new().name(&bin);
    if let Some(ref about) = root_page.about {
        root_builder = root_builder.help(about.clone());
    }
    root_builder = root_builder.flags(root_page.flags).args(root_page.args);

    for sub in root_page.subcommands {
        let sub_cmd = build_subcommand_tree(
            program,
            std::slice::from_ref(&sub.name),
            &sub,
            1,
            options,
            &mut budget,
        );
        root_builder = root_builder.subcommand(sub_cmd);
    }

    let mut root = root_builder.build();
    stamp_full_cmd(&mut root, &[]);

    let mut spec = Spec::default();
    spec.name.clone_from(&bin);
    spec.bin = bin;
    spec.about = root_page.about;
    spec.cmd = root;
    Ok(spec)
}

/// Probes an installed CLI via `--help` and renders IDE-style completions for `target`.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::HelpDiscoveryFailed`] if help discovery fails.
pub fn render_from_help_app(
    program: impl AsRef<OsStr>,
    target: IdeTarget,
    options: &HelpDiscoverOptions,
) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
    let spec = discover_from_help(program, options)?;
    let model = CliModel::from_kdl_spec(spec);
    let content = crate::render_model(&model, target);
    Ok(RenderedAppCompletion {
        bin_name: model.name,
        probe_used: vec!["--help".to_owned()],
        target,
        content,
    })
}

/// Probes an installed CLI via `--help` and returns its generated `.usage.kdl` inside a
/// [`DiscoveredSpec`].
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::HelpDiscoveryFailed`] if help discovery fails.
pub fn render_kdl_from_help_app(
    program: impl AsRef<OsStr>,
    options: &HelpDiscoverOptions,
) -> Result<DiscoveredSpec, UsageIdeCompletionsError> {
    let spec = discover_from_help(program, options)?;
    let raw_kdl = format_spec_kdl(&spec);
    Ok(DiscoveredSpec {
        bin_name: spec.bin,
        probe_used: vec!["--help".to_owned()],
        raw_kdl,
    })
}

struct ProbeBudget {
    remaining: usize,
    visited: BTreeSet<Vec<String>>,
}

fn build_subcommand_tree(
    program: &OsStr,
    path: &[String],
    summary: &ParsedSubcommand,
    depth: usize,
    options: &HelpDiscoverOptions,
    budget: &mut ProbeBudget,
) -> SpecCommand {
    let mut builder = SpecCommandBuilder::new()
        .name(&summary.name)
        .aliases(summary.aliases.iter().cloned());

    let should_probe = depth <= options.max_depth
        && budget.remaining > 0
        && !summary.name.eq_ignore_ascii_case("help")
        && budget.visited.insert(path.to_vec());

    let maybe_page = if should_probe {
        budget.remaining = budget.remaining.saturating_sub(1);
        probe_subcommand_help(program, path, options.timeout)
            .map(|help| parse_help_page(&summary.name, &help))
    } else {
        None
    };

    match maybe_page {
        Some(page) => {
            if let Some(desc) = summary.help.as_ref().or(page.about.as_ref()) {
                builder = builder.help(desc.clone());
            }
            builder = builder.flags(page.flags).args(page.args);
            for child in page.subcommands {
                if child.name == summary.name || path.iter().any(|anc| anc == &child.name) {
                    continue;
                }
                let mut child_path = path.to_vec();
                child_path.push(child.name.clone());
                let child_cmd = build_subcommand_tree(
                    program,
                    &child_path,
                    &child,
                    depth.saturating_add(1),
                    options,
                    budget,
                );
                builder = builder.subcommand(child_cmd);
            }
        }
        None => {
            if let Some(ref desc) = summary.help {
                builder = builder.help(desc.clone());
            }
        }
    }

    builder.build()
}

enum HelpProbeError {
    Fatal(String),
    Retryable(String),
}

fn probe_root_help(
    program: &OsStr,
    timeout: Duration,
) -> Result<(String, Vec<String>), UsageIdeCompletionsError> {
    let mut last_reason = String::new();
    for probe in [&["--help"][..], &["-h"][..], &["help"][..]] {
        let args: Vec<OsString> = probe.iter().map(OsString::from).collect();
        match run_help_probe(program, &args, timeout) {
            Ok(Some(text)) => {
                return Ok((text, probe.iter().map(|s| (*s).to_owned()).collect()));
            }
            Ok(None) => {
                last_reason = format!("`{}` produced no help text", probe.join(" "));
            }
            Err(HelpProbeError::Fatal(reason)) => {
                return Err(UsageIdeCompletionsError::HelpDiscoveryFailed {
                    program: program.to_string_lossy().into_owned(),
                    reason,
                });
            }
            Err(HelpProbeError::Retryable(reason)) => {
                last_reason = reason;
            }
        }
    }

    Err(UsageIdeCompletionsError::HelpDiscoveryFailed {
        program: program.to_string_lossy().into_owned(),
        reason: if last_reason.is_empty() {
            "executable did not emit help text on `--help`, `-h`, or `help`".to_owned()
        } else {
            last_reason
        },
    })
}

fn probe_subcommand_help(program: &OsStr, path: &[String], timeout: Duration) -> Option<String> {
    for flag in ["--help", "-h"] {
        let mut args: Vec<OsString> = path.iter().map(OsString::from).collect();
        args.push(OsString::from(flag));
        if let Ok(Some(text)) = run_help_probe(program, &args, timeout) {
            return Some(text);
        }
    }
    None
}

fn run_help_probe(
    program: &OsStr,
    args: &[OsString],
    timeout: Duration,
) -> Result<Option<String>, HelpProbeError> {
    let spec = CommandSpec {
        program,
        args,
        stdin: None,
        env: None,
        timeout,
    };
    let captured = match run_command_captured(&spec) {
        Ok(captured) => captured,
        Err(CommandRunError::NotFound(err) | CommandRunError::PermissionDenied(err)) => {
            return Err(HelpProbeError::Fatal(format!(
                "failed to spawn executable: {err}"
            )));
        }
        Err(CommandRunError::Spawn(err)) => {
            return Err(HelpProbeError::Retryable(format!(
                "failed to spawn executable: {err}"
            )));
        }
        Err(CommandRunError::TimedOut(limit)) => {
            return Err(HelpProbeError::Retryable(format!(
                "timed out after {}ms",
                limit.as_millis()
            )));
        }
        Err(CommandRunError::Wait(err)) => {
            return Err(HelpProbeError::Retryable(format!(
                "failed waiting for process: {err}"
            )));
        }
    };

    let stdout_text = String::from_utf8_lossy(&captured.stdout.bytes);
    if !stdout_text.trim().is_empty()
        && (captured.status.success() || looks_like_help_output(&stdout_text))
    {
        return Ok(Some(stdout_text.into_owned()));
    }
    let stderr_text = String::from_utf8_lossy(&captured.stderr.bytes);
    if !stderr_text.trim().is_empty() && looks_like_help_output(&stderr_text) {
        return Ok(Some(stderr_text.into_owned()));
    }
    Ok(None)
}

fn looks_like_help_output(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("usage:")
        || lower.contains("options:")
        || lower.contains("commands:")
        || lower.contains("flags:")
}

fn resolve_help_bin_name(program: &OsStr, explicit: Option<&str>) -> String {
    if let Some(name) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return name.to_owned();
    }
    let fallback = Path::new(program)
        .file_name()
        .and_then(OsStr::to_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("cli");
    for suffix in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(split_idx) = fallback.len().checked_sub(suffix.len())
            && split_idx > 0
            && let Some((head, tail)) = fallback.split_at_checked(split_idx)
            && tail.eq_ignore_ascii_case(suffix)
        {
            return head.to_owned();
        }
    }
    fallback.to_owned()
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<HelpDiscoverOptions>();
};
