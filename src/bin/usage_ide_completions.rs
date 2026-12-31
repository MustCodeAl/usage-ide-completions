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
Pass `-` or omit the input path to read from stdin.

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
    #[error("unexpected extra argument '{arg}' (expected at most one input path)")]
    UnexpectedArgument { arg: String },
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

#[derive(Debug, PartialEq, Eq)]
enum InputSource {
    Stdin,
    File(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
struct RenderRequest {
    target: IdeTarget,
    input: InputSource,
    out_path: Option<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Help,
    Version,
    ListTargets,
    Render(RenderRequest),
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

fn parse_args<I>(raw_args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = String>,
{
    let mut args = raw_args.into_iter();
    let mut target_str: Option<String> = None;
    let mut input: Option<InputSource> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut positional_only = false;

    while let Some(arg) = args.next() {
        if positional_only {
            set_input(&mut input, arg)?;
            continue;
        }
        match arg.as_str() {
            "--" => {
                positional_only = true;
            }
            "-h" | "--help" => return Ok(CliAction::Help),
            "-V" | "--version" => return Ok(CliAction::Version),
            "--list-targets" => return Ok(CliAction::ListTargets),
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
                out_path = Some(parse_out_path(&value)?);
            }
            "-" => set_input(&mut input, arg)?,
            other => {
                if let Some(value) = other
                    .strip_prefix("--target=")
                    .or_else(|| other.strip_prefix("-t="))
                {
                    if value.is_empty() {
                        return Err(CliError::MissingFlagValue { flag: "--target" });
                    }
                    target_str = Some(value.to_owned());
                } else if let Some(value) = other
                    .strip_prefix("--out=")
                    .or_else(|| other.strip_prefix("-o="))
                {
                    out_path = Some(parse_out_path(value)?);
                } else if !other.starts_with('-') {
                    set_input(&mut input, arg)?;
                } else {
                    return Err(CliError::UnknownFlag {
                        flag: other.to_owned(),
                    });
                }
            }
        }
    }

    let target = match target_str {
        Some(raw) => IdeTarget::parse(&raw)?,
        None => IdeTarget::default(),
    };
    Ok(CliAction::Render(RenderRequest {
        target,
        input: input.unwrap_or(InputSource::Stdin),
        out_path,
    }))
}

fn parse_out_path(raw: &str) -> Result<PathBuf, CliError> {
    if raw.is_empty() {
        return Err(CliError::MissingFlagValue { flag: "--out" });
    }
    Ok(PathBuf::from(raw))
}

fn set_input(slot: &mut Option<InputSource>, arg: String) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::UnexpectedArgument { arg });
    }
    *slot = Some(if arg == "-" {
        InputSource::Stdin
    } else {
        InputSource::File(PathBuf::from(arg))
    });
    Ok(())
}

fn run() -> Result<(), CliError> {
    match parse_args(std::env::args().skip(1))? {
        CliAction::Help => io::stdout()
            .write_all(HELP_TEXT.as_bytes())
            .map_err(|source| CliError::WriteStdout { source }),
        CliAction::Version => writeln!(
            io::stdout(),
            "{} {}",
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION")
        )
        .map_err(|source| CliError::WriteStdout { source }),
        CliAction::ListTargets => {
            let mut stdout = io::stdout();
            for target in IdeTarget::ALL {
                writeln!(stdout, "{target}").map_err(|source| CliError::WriteStdout { source })?;
            }
            Ok(())
        }
        CliAction::Render(request) => execute_render(request),
    }
}

fn execute_render(request: RenderRequest) -> Result<(), CliError> {
    let kdl = match request.input {
        InputSource::File(path) => {
            fs::read_to_string(&path).map_err(|source| CliError::ReadFile { path, source })?
        }
        InputSource::Stdin => {
            let mut buf = String::new();
            io::stdin()
                .read_to_string(&mut buf)
                .map_err(|source| CliError::ReadStdin { source })?;
            buf
        }
    };

    let rendered = render_from_kdl(&kdl, request.target)?;
    match request.out_path {
        Some(path) => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent).map_err(|source| CliError::CreateDir {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            fs::write(&path, rendered).map_err(|source| CliError::WriteFile { path, source })
        }
        None => io::stdout()
            .write_all(rendered.as_bytes())
            .map_err(|source| CliError::WriteStdout { source }),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use usage_ide_completions::IdeTarget;

    use super::{CliAction, CliError, InputSource, RenderRequest, parse_args};

    fn parse(args: &[&str]) -> Result<CliAction, CliError> {
        parse_args(args.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn parses_equals_syntax_stdin_dash_and_double_dash() {
        let eq = parse(&["--target=carapace", "--out=out.yaml", "-"])
            .expect("equals syntax and stdin dash should parse");
        assert_eq!(
            eq,
            CliAction::Render(RenderRequest {
                target: IdeTarget::Carapace,
                input: InputSource::Stdin,
                out_path: Some(PathBuf::from("out.yaml")),
            }),
            "parsed request should match equals-form flags and stdin"
        );

        let dash_file = parse(&["-t=nu", "--", "-spec.usage.kdl"])
            .expect("double dash should allow leading-hyphen filename");
        assert_eq!(
            dash_file,
            CliAction::Render(RenderRequest {
                target: IdeTarget::Nushell,
                input: InputSource::File(PathBuf::from("-spec.usage.kdl")),
                out_path: None,
            }),
            "filename after `--` should be treated as a file path"
        );
    }

    #[test]
    fn rejects_missing_values_unknown_flags_and_extra_args() {
        assert!(
            matches!(
                parse(&["--target"]),
                Err(CliError::MissingFlagValue { flag: "--target" })
            ),
            "bare --target must error"
        );
        assert!(
            matches!(
                parse(&["--target="]),
                Err(CliError::MissingFlagValue { flag: "--target" })
            ),
            "empty --target= must error"
        );
        assert!(
            matches!(
                parse(&["--out"]),
                Err(CliError::MissingFlagValue { flag: "--out" })
            ),
            "bare --out must error"
        );
        assert!(
            matches!(
                parse(&["--out="]),
                Err(CliError::MissingFlagValue { flag: "--out" })
            ),
            "empty --out= must error"
        );
        assert!(
            matches!(
                parse(&["--nope"]),
                Err(CliError::UnknownFlag { ref flag }) if flag == "--nope"
            ),
            "unknown flag must error"
        );
        assert!(
            matches!(
                parse(&["first.kdl", "second.kdl"]),
                Err(CliError::UnexpectedArgument { ref arg }) if arg == "second.kdl"
            ),
            "second positional path must error"
        );
    }
}
