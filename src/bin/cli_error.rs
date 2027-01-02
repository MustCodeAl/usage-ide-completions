//! CLI help banners and [`jdx_err::Diagnostic`]-enabled error types for `usage-ide-completions`.

use std::borrow::Cow;
use std::io;
use std::path::PathBuf;

use jdx_err::{Diagnostic, Label, Severity, Source};
use thiserror::Error;
use usage_ide_completions::UsageIdeCompletionsError;

pub(crate) const HELP_TEXT: &str = "\
usage-ide-completions [OPTIONS] [spec.usage.kdl]
usage-ide-completions generate completion [FLAGS] <TARGET> <BIN>
usage-ide-completions auto-install [FLAGS] <TARGET> <BIN>...
usage-ide-completions <USAGE_SUBCOMMAND> [ARGS...]

Generate IDE-style terminal completion specs, Usage KDL specs, and Warp Workflows from
a Usage KDL file, stdin, a --usage-cmd command, an installed CLI binary (probing Usage
specs first with automatic --help fallback), a #USAGE script, or captured --help text.
Also acts as a drop-in wrapper around `usage`.

SUBCOMMANDS:
  generate completion (alias: generate c)
                          Drop-in compatible with `usage generate completion` for
                          IDE targets, `kdl`, and delegated `usage` shells; automatically
                          discovers Usage specs and falls back to `--help` when no source
                          flag is passed
  auto-install (alias: auto)
                          Auto-discover (Usage spec with `--help` fallback) and install
                          completions for one or more CLI binaries in one command
  <usage subcommand>      Transparently forwarded to `usage` (lint, exec, bash, zsh,
                          fish, complete-word, generate manpage/markdown/sdk/json, ...)

OPTIONS:
  -t, --target <TARGET>   Output target (default: warp)
                          Targets: warp, inshellisense, inshellisense-json,
                                   carapace, nushell, warp-workflows, fig, kdl
  -a, --from-app <BIN>    Probe an installed CLI binary (Usage spec with --help fallback)
      --no-help-fallback  Disable automatic --help fallback for --from-app (Usage spec only)
      --spec-args <ARGS>  Explicit whitespace-split args passed to --from-app
      --usage-cmd <CMD>   Command that prints Usage KDL spec to stdout
      --from-script <PATH>
                          Extract embedded #USAGE spec from a script file
      --from-help <BIN>   Discover commands/flags recursively from `<BIN> --help`
      --help-max-depth <N>
                          Maximum subcommand recursion depth for --help discovery (default: 3)
      --help-file <PATH>  Parse captured `--help` text from a file
      --usage-bin <BIN>   Real `usage` binary for delegation/pass-through (env: JDX_USAGE_BIN)
  -o, --out <PATH>        Write output to file instead of stdout
      --install           Write output to the standard install path for --target
      --force             Replace an existing non-generated file during --install
      --list-targets      Print supported target names and exit
  -V, --version           Print version information
  -h, --help              Print this help message

NOTES:
  The `warp`, `inshellisense`, and `fig` targets emit the open-source MIT
  withfig/autocomplete (`Fig.Spec`) TypeScript format consumed by Warp Terminal,
  Microsoft Inshellisense, and community completion runtimes.
";

pub(crate) const GENERATE_HELP_TEXT: &str = "\
usage-ide-completions generate completion [FLAGS] <TARGET> <BIN>
usage-ide-completions generate c [FLAGS] <TARGET> <BIN>

Drop-in compatible with `usage generate completion` for IDE targets, `kdl`, and `usage` shells.
With no spec-source flag, probes `<BIN>` for a native Usage spec and automatically falls back
to bounded recursive `--help` discovery (piping synthesized KDL to `usage` for shells).

ARGS:
  <TARGET>                IDE target (warp, warp-workflows, inshellisense,
                          inshellisense-json, carapace, nushell, fig), `kdl`, or usage shell
                          (bash, zsh, fish, nu, powershell, elvish)
  <BIN>                   CLI binary name (or executable path) to generate completions for

FLAGS:
  -f, --file <FILE>       Usage KDL file, #USAGE script, or `-` for stdin
      --usage-cmd <CMD>   Command that prints the CLI's Usage KDL spec
      --cache-key <KEY>   Cache key for --usage-cmd (forwarded to `usage` CLI)
      --from-help [BIN]   Discover spec directly from `--help` (defaults to <BIN>)
      --no-help-fallback  Require a native Usage spec when auto-probing (no `--help` fallback)
      --help-max-depth <N>
                          Maximum subcommand recursion depth for `--help` discovery (default: 3)
      --help-file <PATH>  Parse captured `--help` text from a file
      --usage-bin <BIN>   `usage` executable for shell delegation (env: JDX_USAGE_BIN)
      --via-usage         Delegate nushell/nu to `usage generate completion nu`
  -o, --out <PATH>        Write output to file instead of stdout
      --install           Write output to the target's standard install path
      --force             Replace a foreign file at the install path (requires --install)
  -h, --help              Print this help message
";

pub(crate) const AUTO_INSTALL_HELP_TEXT: &str = "\
usage-ide-completions auto-install [FLAGS] <TARGET> <BIN>...
usage-ide-completions auto [FLAGS] <TARGET> <BIN>...

Discover completions for one or more installed CLI binaries (probing native Usage specs first
and falling back automatically to bounded recursive `--help` discovery) and install each one
to `<TARGET>`'s standard completion path.

ARGS:
  <TARGET>                Installable IDE target (warp, warp-workflows, inshellisense,
                          inshellisense-json, carapace, nushell, fig) or usage shell
                          (bash, zsh, fish, nu, powershell, elvish)
  <BIN>...                One or more CLI binary names or executable paths

FLAGS:
      --force             Replace existing non-generated files at install paths
      --no-help-fallback  Require native Usage specs only (disable `--help` fallback)
      --help-max-depth <N>
                          Maximum subcommand recursion depth for `--help` fallback (default: 3)
      --usage-bin <BIN>   `usage` executable for shell delegation (env: JDX_USAGE_BIN)
      --via-usage         Delegate nushell/nu installation to `usage generate completion nu`
  -h, --help              Print this help message
";

#[derive(Debug, Error)]
pub(crate) enum CliError {
    #[error("missing value after {flag}")]
    MissingFlagValue { flag: &'static str },
    #[error("invalid value '{value}' for {flag}")]
    InvalidFlagValue { flag: &'static str, value: String },
    #[error("missing required argument {name} (run with --help)")]
    MissingPositional { name: &'static str },
    #[error("missing subcommand after '{parent}' (expected '{expected}')")]
    MissingSubcommand {
        parent: &'static str,
        expected: &'static str,
    },
    #[error("unknown flag '{flag}' (run with --help)")]
    UnknownFlag { flag: String },
    #[error("unexpected extra argument '{arg}' (expected at most one input path)")]
    UnexpectedArgument { arg: String },
    #[error(
        "conflicting input sources: specify only one of a file path/`-`, --from-app, --usage-cmd, --from-script, --from-help, or --help-file"
    )]
    ConflictingInputs,
    #[error("--spec-args can only be used together with --from-app")]
    SpecArgsRequiresFromApp,
    #[error("--cache-key can only be used together with --usage-cmd")]
    CacheKeyRequiresUsageCmd,
    #[error("--help-max-depth requires --from-help or automatic --help fallback")]
    HelpMaxDepthRequiresFromHelp,
    #[error(
        "--no-help-fallback requires --from-app, auto-install, or zero-flag generate completion"
    )]
    NoHelpFallbackRequiresAutoDiscovery,
    #[error("--force can only be used together with --install")]
    ForceRequiresInstall,
    #[error("--install cannot be combined with -o/--out")]
    ConflictingOutput,
    #[error(transparent)]
    Render(#[from] UsageIdeCompletionsError),
    #[error("failed reading '{}': {source}", path.display())]
    ReadFile {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed reading Usage KDL from stdin: {source}")]
    ReadStdin {
        #[source]
        source: io::Error,
    },
    #[error("failed creating directory '{}': {source}", path.display())]
    CreateDir {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed writing '{}': {source}", path.display())]
    WriteFile {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed writing stdout: {source}")]
    WriteStdout {
        #[source]
        source: io::Error,
    },
    #[error("failed writing stderr: {source}")]
    WriteStderr {
        #[source]
        source: io::Error,
    },
}

impl Diagnostic for CliError {
    fn code(&self) -> Option<Cow<'_, str>> {
        match self {
            Self::Render(err) => err.code(),
            Self::MissingFlagValue { .. } => {
                Some(Cow::Borrowed("usage_ide_completions::cli::missing_value"))
            }
            Self::InvalidFlagValue { .. } => {
                Some(Cow::Borrowed("usage_ide_completions::cli::invalid_value"))
            }
            Self::MissingPositional { .. } => {
                Some(Cow::Borrowed("usage_ide_completions::cli::missing_arg"))
            }
            Self::MissingSubcommand { .. } => Some(Cow::Borrowed(
                "usage_ide_completions::cli::missing_subcommand",
            )),
            Self::UnknownFlag { .. } => {
                Some(Cow::Borrowed("usage_ide_completions::cli::unknown_flag"))
            }
            Self::UnexpectedArgument { .. } => {
                Some(Cow::Borrowed("usage_ide_completions::cli::unexpected_arg"))
            }
            Self::ConflictingInputs => Some(Cow::Borrowed(
                "usage_ide_completions::cli::conflicting_inputs",
            )),
            Self::SpecArgsRequiresFromApp
            | Self::CacheKeyRequiresUsageCmd
            | Self::HelpMaxDepthRequiresFromHelp
            | Self::NoHelpFallbackRequiresAutoDiscovery
            | Self::ForceRequiresInstall
            | Self::ConflictingOutput => {
                Some(Cow::Borrowed("usage_ide_completions::cli::invalid_flags"))
            }
            Self::ReadFile { .. }
            | Self::ReadStdin { .. }
            | Self::CreateDir { .. }
            | Self::WriteFile { .. }
            | Self::WriteStdout { .. }
            | Self::WriteStderr { .. } => Some(Cow::Borrowed("usage_ide_completions::cli::io")),
        }
    }

    fn severity(&self) -> Severity {
        match self {
            Self::Render(err) => err.severity(),
            _ => Severity::Error,
        }
    }

    fn help(&self) -> Option<Cow<'_, str>> {
        match self {
            Self::Render(err) => err.help(),
            Self::UnknownFlag { .. }
            | Self::MissingPositional { .. }
            | Self::MissingSubcommand { .. } => Some(Cow::Borrowed(
                "Run `usage-ide-completions --help` for usage and flags.",
            )),
            Self::ForceRequiresInstall => {
                Some(Cow::Borrowed("Add `--install` when passing `--force`."))
            }
            _ => None,
        }
    }

    fn source_code(&self) -> Option<&Source> {
        match self {
            Self::Render(err) => err.source_code(),
            _ => None,
        }
    }

    fn labels(&self) -> Vec<Label> {
        match self {
            Self::Render(err) => err.labels(),
            _ => Vec::new(),
        }
    }

    fn related(&self) -> Vec<&dyn Diagnostic> {
        match self {
            Self::Render(err) => err.related(),
            _ => Vec::new(),
        }
    }
}
