//! Automatic CLI spec discovery with native Usage spec probing and `--help` fallback.

use std::ffi::OsStr;

use crate::discover::{
    AppDiscoveryOptions, DiscoveredSpec, RenderedAppCompletion, discover_app_spec_with,
};
use crate::error::{ProbeFailure, UsageIdeCompletionsError};
use crate::help_discover::{HelpDiscoverOptions, render_kdl_from_help_app};
use crate::target::IdeTarget;

/// Strategy controlling whether CLI discovery probes Usage endpoints, `--help`, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum SpecDiscoveryMode {
    /// Probe only native Usage KDL endpoints (`__usage_spec__`, `usage`, `--usage-spec`, ...).
    UsageSpecOnly,
    /// Probe native Usage KDL endpoints first, automatically falling back to `--help` discovery.
    #[default]
    AutoFallbackToHelp,
    /// Skip native Usage KDL probes and synthesize the spec directly from `--help` output.
    HelpOnly,
}

/// Origin of a specification returned by automatic CLI app discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DiscoveredSpecSource {
    /// Spec emitted directly by a native Usage KDL endpoint on the target binary.
    UsageSpec,
    /// Spec synthesized by falling back to bounded recursive `--help` discovery.
    HelpFallback,
}

/// Discovered CLI specification annotated with whether it came from a native Usage spec or
/// automatic `--help` fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredAppSpec {
    /// Discovered specification payload, binary name, and probe arguments used.
    pub spec: DiscoveredSpec,
    /// Whether the specification came from a native Usage endpoint or `--help` fallback.
    pub source: DiscoveredSpecSource,
}

impl DiscoveredAppSpec {
    /// Renders this discovered specification into the requested [`IdeTarget`] format.
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::InvalidKdl`] if `spec.raw_kdl` is not valid Usage KDL.
    pub fn render(
        &self,
        target: IdeTarget,
    ) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
        self.spec.render(target)
    }
}

/// Probes an installed CLI binary for a native Usage spec and automatically falls back to
/// bounded recursive `--help` discovery when the binary does not expose a Usage spec.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::AppDiscoveryFailed`] if the binary cannot be executed or
/// neither native Usage probing nor `--help` fallback yields a specification.
pub fn discover_app_spec_with_fallback(
    program: impl AsRef<OsStr>,
    probe_options: &AppDiscoveryOptions,
    help_options: &HelpDiscoverOptions,
) -> Result<DiscoveredAppSpec, UsageIdeCompletionsError> {
    let program = program.as_ref();
    match discover_app_spec_with(program, probe_options) {
        Ok(spec) => Ok(DiscoveredAppSpec {
            spec,
            source: DiscoveredSpecSource::UsageSpec,
        }),
        Err(UsageIdeCompletionsError::AppDiscoveryFailed {
            program: prog_name,
            mut attempts,
        }) => {
            if is_unspawnable_probe(&attempts) {
                return Err(UsageIdeCompletionsError::AppDiscoveryFailed {
                    program: prog_name,
                    attempts,
                });
            }
            let effective_help = inherit_bin_override(probe_options, help_options);
            match render_kdl_from_help_app(program, &effective_help) {
                Ok(spec) => Ok(DiscoveredAppSpec {
                    spec,
                    source: DiscoveredSpecSource::HelpFallback,
                }),
                Err(UsageIdeCompletionsError::HelpDiscoveryFailed { reason, .. }) => {
                    attempts.push(ProbeFailure {
                        args: vec!["--help".to_owned()],
                        reason,
                    });
                    Err(UsageIdeCompletionsError::AppDiscoveryFailed {
                        program: prog_name,
                        attempts,
                    })
                }
                Err(err) => Err(err),
            }
        }
        Err(err) => Err(err),
    }
}

/// Discovers a CLI specification using an explicit [`SpecDiscoveryMode`].
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::AppDiscoveryFailed`] or
/// [`UsageIdeCompletionsError::HelpDiscoveryFailed`] if discovery fails under `mode`.
pub fn discover_app_spec_with_mode(
    program: impl AsRef<OsStr>,
    mode: SpecDiscoveryMode,
    probe_options: &AppDiscoveryOptions,
    help_options: &HelpDiscoverOptions,
) -> Result<DiscoveredAppSpec, UsageIdeCompletionsError> {
    match mode {
        SpecDiscoveryMode::UsageSpecOnly => {
            let spec = discover_app_spec_with(program, probe_options)?;
            Ok(DiscoveredAppSpec {
                spec,
                source: DiscoveredSpecSource::UsageSpec,
            })
        }
        SpecDiscoveryMode::AutoFallbackToHelp => {
            discover_app_spec_with_fallback(program, probe_options, help_options)
        }
        SpecDiscoveryMode::HelpOnly => {
            let effective_help = inherit_bin_override(probe_options, help_options);
            let spec = render_kdl_from_help_app(program, &effective_help)?;
            Ok(DiscoveredAppSpec {
                spec,
                source: DiscoveredSpecSource::HelpFallback,
            })
        }
    }
}

/// Discovers a CLI's specification using native Usage probes with automatic `--help` fallback
/// and renders IDE-style completions for `target`.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::AppDiscoveryFailed`] if both Usage probing and `--help`
/// fallback fail, or [`UsageIdeCompletionsError::InvalidKdl`] if rendering fails.
pub fn render_from_app_auto(
    program: impl AsRef<OsStr>,
    target: IdeTarget,
) -> Result<RenderedAppCompletion, UsageIdeCompletionsError> {
    let discovered = discover_app_spec_with_fallback(
        program,
        &AppDiscoveryOptions::default(),
        &HelpDiscoverOptions::default(),
    )?;
    discovered.render(target)
}

pub(crate) fn fallback_note(discovered: &DiscoveredAppSpec) -> String {
    match discovered.source {
        DiscoveredSpecSource::UsageSpec => String::new(),
        DiscoveredSpecSource::HelpFallback => format!(
            "note: no Usage spec found for '{}'; synthesized completions from --help output\n",
            discovered.spec.bin_name
        ),
    }
}

fn inherit_bin_override(
    probe_options: &AppDiscoveryOptions,
    help_options: &HelpDiscoverOptions,
) -> HelpDiscoverOptions {
    let mut opts = help_options.clone();
    if opts.bin_name_override().is_none()
        && let Some(name) = probe_options.bin_name_override()
    {
        opts = opts.with_bin_name(name);
    }
    opts
}

fn is_unspawnable_probe(attempts: &[ProbeFailure]) -> bool {
    attempts.len() == 1
        && attempts
            .first()
            .is_some_and(|attempt| attempt.reason.starts_with("failed to spawn executable:"))
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SpecDiscoveryMode>();
    assert_send_sync::<DiscoveredSpecSource>();
    assert_send_sync::<DiscoveredAppSpec>();
};
