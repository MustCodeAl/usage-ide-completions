//! CLI entrypoint for generating IDE-style terminal completions from a `.usage.kdl` spec.

use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use thiserror::Error;
use usage_ide_completions::{IdeTarget, UsageIdeCompletionsError, render_from_kdl};

const HELP_TEXT: &str = "\
usage-ide-completions [OPTIONS] [spec.usage.kdl]

Generate IDE-style terminal completion specs and Warp Workflows from a Usage KDL file (or stdin).

OPTIONS:
  -t, --target <TARGET>   Output target (default: warp)
                          Targets: warp, inshellisense, inshellisense-json,
                                   carapace, nushell, warp-workflows, fig
  -o, --out <PATH>        Write output to file instead of stdout
      --list-targets      Print supported target names and exit
  -V, --version           Print version information
  -h, --help              Print this help message

NOTES:
  The `warp`, `inshellisense`, and `fig` targets emit the open-source MIT
  withfig/autocomplete (`Fig.Spec`) TypeScript format consumed by Warp Terminal,
  Microsoft Inshellisense, and community completion runtimes.
";

#[derive(Debug, Error)]
enum CliError {
    #[error("missing value after {flag}")]
    MissingFlagValue { flag: &'static str },
    #[error("unknown flag '{flag}' (run with --help)")]
    UnknownFlag { flag: String },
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
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(io::stderr(), "error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), CliError> {
    let mut args = std::env::args().skip(1);
    let mut target_str: Option<String> = None;
    let mut input_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                io::stdout()
                    .write_all(HELP_TEXT.as_bytes())
                    .map_err(|source| CliError::WriteStdout { source })?;
                return Ok(());
            }
            "-V" | "--version" => {
                writeln!(
                    io::stdout(),
                    "{} {}",
                    env!("CARGO_PKG_NAME"),
                    env!("CARGO_PKG_VERSION")
                )
                .map_err(|source| CliError::WriteStdout { source })?;
                return Ok(());
            }
            "--list-targets" => {
                let mut stdout = io::stdout();
                for target in IdeTarget::ALL {
                    writeln!(stdout, "{target}")
                        .map_err(|source| CliError::WriteStdout { source })?;
                }
                return Ok(());
            }
            "-t" | "--target" => {
                let value = args
                    .next()
                    .ok_or(CliError::MissingFlagValue { flag: "--target" })?;
                target_str = Some(value);
            }
            "-o" | "--out" => {
                let value = args
                    .next()
                    .ok_or(CliError::MissingFlagValue { flag: "--out" })?;
                out_path = Some(PathBuf::from(value));
            }
            other if !other.starts_with('-') => {
                input_path = Some(PathBuf::from(other));
            }
            other => {
                return Err(CliError::UnknownFlag {
                    flag: other.to_owned(),
                });
            }
        }
    }

    let target = IdeTarget::parse(target_str.as_deref().unwrap_or("warp"))?;
    let kdl = match input_path {
        Some(path) => {
            fs::read_to_string(&path).map_err(|source| CliError::ReadFile { path, source })?
        }
        None => {
            let mut buf = String::new();
            io::stdin()
                .read_to_string(&mut buf)
                .map_err(|source| CliError::ReadStdin { source })?;
            buf
        }
    };

    let rendered = render_from_kdl(&kdl, target)?;
    match out_path {
        Some(path) => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent).map_err(|source| CliError::CreateDir {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            fs::write(&path, rendered).map_err(|source| CliError::WriteFile { path, source })?;
        }
        None => {
            io::stdout()
                .write_all(rendered.as_bytes())
                .map_err(|source| CliError::WriteStdout { source })?;
        }
    }
    Ok(())
}
