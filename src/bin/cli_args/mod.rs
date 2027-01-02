//! Argument parsing and transparent `usage` wrapper routing for `usage-ide-completions`.

mod auto_install;
mod generate;
mod types;

use std::path::PathBuf;

use usage_ide_completions::{
    IdeTarget, OverwritePolicy, SpecDiscoveryMode, UsageIdeCompletionsError,
};

use super::{CliError, HELP_TEXT};
use auto_install::parse_auto_install;
use generate::parse_generate_subcommand;
use types::{ArgMode, OutputMode, OutputOptions};
pub(crate) use types::{
    AutoInstallCliRequest, CliAction, GenerateCliRequest, GenerateSpecInput, InputSource,
    OutputDestination, RenderRequest, TopLevelTarget, WrapperIdentity,
};

/// Standard `usage` CLI subcommands forwarded transparently to the real `usage` binary.
const PASSTHROUGH_SUBCOMMANDS: &[&str] = &[
    "bash",
    "complete-word",
    "diff",
    "exec",
    "x",
    "explain",
    "fish",
    "help",
    "lint",
    "mcp",
    "powershell",
    "sponsors",
    "zsh",
];

enum RawInput {
    Stdin,
    File(PathBuf),
    App(String),
    UsageCmd(String),
    Script(PathBuf),
    HelpApp(String),
    HelpFile(PathBuf),
}

struct TopParseState {
    target_str: Option<String>,
    input: Option<RawInput>,
    spec_args: Option<Vec<String>>,
    discovery_mode: Option<SpecDiscoveryMode>,
    help_max_depth: Option<usize>,
    output: OutputOptions,
    arg_mode: ArgMode,
}

pub(crate) fn parse_args<I>(raw_args: I, identity: WrapperIdentity) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = String>,
{
    let mut args = raw_args.into_iter().peekable();
    let leading_usage_bin = consume_leading_usage_bin(&mut args)?;

    if let Some(first) = args.peek().map(String::as_str) {
        if matches!(first, "generate" | "g") {
            let word = args.next().unwrap_or_default();
            return parse_generate_subcommand(leading_usage_bin, &word, &mut args);
        }
        if matches!(first, "auto-install" | "auto") {
            let _ = args.next();
            return parse_auto_install(leading_usage_bin, &mut args);
        }
        if is_passthrough_subcommand(first) {
            return Ok(CliAction::Passthrough {
                usage_bin: leading_usage_bin,
                args: args.collect(),
            });
        }
        if identity == WrapperIdentity::UsageAlias
            && matches!(
                first,
                "-V" | "--version" | "--usage-spec" | "__usage_spec__" | "--completions"
            )
        {
            return Ok(CliAction::Passthrough {
                usage_bin: leading_usage_bin,
                args: args.collect(),
            });
        }
    }

    parse_top_level(&mut args)
}

fn consume_leading_usage_bin(
    args: &mut std::iter::Peekable<impl Iterator<Item = String>>,
) -> Result<Option<String>, CliError> {
    let Some(first) = args.peek().map(String::as_str) else {
        return Ok(None);
    };
    if first == "--usage-bin" {
        let _ = args.next();
        return take_value(None, args, "--usage-bin").map(Some);
    }
    if first.starts_with("--usage-bin=") {
        let full = args.next().unwrap_or_default();
        let (_, val) = split_flag(&full);
        return take_value(val, args, "--usage-bin").map(Some);
    }
    Ok(None)
}

fn is_passthrough_subcommand(word: &str) -> bool {
    PASSTHROUGH_SUBCOMMANDS.contains(&word)
}

fn parse_top_level(args: &mut impl Iterator<Item = String>) -> Result<CliAction, CliError> {
    let mut state = TopParseState {
        target_str: None,
        input: None,
        spec_args: None,
        discovery_mode: None,
        help_max_depth: None,
        output: OutputOptions::new(),
        arg_mode: ArgMode::Normal,
    };

    while let Some(arg) = args.next() {
        if state.arg_mode == ArgMode::PositionalOnly || arg == "-" || !arg.starts_with('-') {
            set_positional_input(&mut state.input, arg)?;
            continue;
        }
        if arg == "--" {
            state.arg_mode = ArgMode::PositionalOnly;
            continue;
        }
        if let Some(early) = parse_top_flag(&mut state, arg, args)? {
            return Ok(early);
        }
    }

    finalize_top_level(state).map(CliAction::Render)
}

fn parse_top_flag(
    state: &mut TopParseState,
    arg: String,
    args: &mut impl Iterator<Item = String>,
) -> Result<Option<CliAction>, CliError> {
    let (flag, inline) = split_flag(&arg);
    match (flag, inline) {
        ("-h" | "--help", None) => return Ok(Some(CliAction::Help(HELP_TEXT))),
        ("-V" | "--version", None) => return Ok(Some(CliAction::Version)),
        ("--list-targets", None) => return Ok(Some(CliAction::ListTargets)),
        ("--install", None) => state.output.mode = OutputMode::Install,
        ("--force", None) => state.output.overwrite = OverwritePolicy::Force,
        ("--no-help-fallback", None) => {
            state.discovery_mode = Some(SpecDiscoveryMode::UsageSpecOnly);
        }
        ("-t" | "--target", val) => {
            state.target_str = Some(take_value(val, args, "--target")?);
        }
        ("-o" | "--out", val) => {
            state.output.out_path = Some(PathBuf::from(take_value(val, args, "--out")?));
        }
        ("-a" | "--from-app", val) => {
            let prog = take_value(val, args, "--from-app")?;
            set_flag_input(&mut state.input, RawInput::App(prog))?;
        }
        ("--usage-cmd", val) => {
            let cmd = take_value(val, args, "--usage-cmd")?;
            set_flag_input(&mut state.input, RawInput::UsageCmd(cmd))?;
        }
        ("--spec-args", val) => {
            state.spec_args = Some(parse_spec_args(&take_value(val, args, "--spec-args")?)?);
        }
        ("--from-script", val) => {
            let path = PathBuf::from(take_value(val, args, "--from-script")?);
            set_flag_input(&mut state.input, RawInput::Script(path))?;
        }
        ("--from-help", val) => {
            let prog = take_value(val, args, "--from-help")?;
            set_flag_input(&mut state.input, RawInput::HelpApp(prog))?;
        }
        ("--help-file", val) => {
            let path = PathBuf::from(take_value(val, args, "--help-file")?);
            set_flag_input(&mut state.input, RawInput::HelpFile(path))?;
        }
        ("--help-max-depth", val) => {
            state.help_max_depth = Some(parse_help_max_depth(&take_value(
                val,
                args,
                "--help-max-depth",
            )?)?);
        }
        ("--usage-bin", val) => {
            let _ = take_value(val, args, "--usage-bin")?;
        }
        _ => return Err(CliError::UnknownFlag { flag: arg }),
    }
    Ok(None)
}

fn finalize_top_level(state: TopParseState) -> Result<RenderRequest, CliError> {
    let output = state.output.finalize()?;
    let target = match state.target_str {
        Some(raw) => TopLevelTarget::parse(&raw)?,
        None => TopLevelTarget::Ide(IdeTarget::default()),
    };
    if target == TopLevelTarget::UsageKdl && matches!(output, OutputDestination::Install(_)) {
        return Err(CliError::Render(
            UsageIdeCompletionsError::UnsupportedTargetOperation {
                target: "kdl".to_owned(),
                operation: "--install",
            },
        ));
    }

    let input = match (
        state.input,
        state.spec_args,
        state.discovery_mode,
        state.help_max_depth,
    ) {
        (Some(RawInput::App(program)), spec_args, discovery_mode, max_depth) => {
            let mode = discovery_mode.unwrap_or(SpecDiscoveryMode::AutoFallbackToHelp);
            if mode == SpecDiscoveryMode::UsageSpecOnly && max_depth.is_some() {
                return Err(CliError::HelpMaxDepthRequiresFromHelp);
            }
            InputSource::App {
                program,
                spec_args,
                discovery_mode: mode,
                max_depth,
            }
        }
        (_, Some(_), _, _) => return Err(CliError::SpecArgsRequiresFromApp),
        (_, None, Some(_), _) => return Err(CliError::NoHelpFallbackRequiresAutoDiscovery),
        (Some(RawInput::HelpApp(program)), None, None, max_depth) => {
            InputSource::HelpApp { program, max_depth }
        }
        (_, None, None, Some(_)) => return Err(CliError::HelpMaxDepthRequiresFromHelp),
        (Some(RawInput::UsageCmd(cmd)), None, None, None) => InputSource::UsageCmd(cmd),
        (Some(RawInput::Script(path)), None, None, None) => InputSource::Script(path),
        (Some(RawInput::HelpFile(path)), None, None, None) => InputSource::HelpFile(path),
        (Some(RawInput::File(path)), None, None, None) => InputSource::File(path),
        (Some(RawInput::Stdin) | None, None, None, None) => InputSource::Stdin,
    };

    Ok(RenderRequest {
        target,
        input,
        output,
    })
}

pub(super) fn split_flag(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((flag, value)) => (flag, Some(value)),
        None => (arg, None),
    }
}

pub(super) fn take_value(
    inline: Option<&str>,
    args: &mut impl Iterator<Item = String>,
    flag: &'static str,
) -> Result<String, CliError> {
    let raw = match inline {
        Some(val) => val.to_owned(),
        None => args.next().ok_or(CliError::MissingFlagValue { flag })?,
    };
    if raw.is_empty() {
        return Err(CliError::MissingFlagValue { flag });
    }
    Ok(raw)
}

pub(super) fn parse_help_max_depth(raw: &str) -> Result<usize, CliError> {
    raw.parse::<usize>()
        .map_err(|_| CliError::InvalidFlagValue {
            flag: "--help-max-depth",
            value: raw.to_owned(),
        })
}

fn parse_spec_args(raw: &str) -> Result<Vec<String>, CliError> {
    let args: Vec<String> = raw.split_whitespace().map(ToOwned::to_owned).collect();
    if args.is_empty() {
        return Err(CliError::MissingFlagValue {
            flag: "--spec-args",
        });
    }
    Ok(args)
}

fn set_positional_input(slot: &mut Option<RawInput>, arg: String) -> Result<(), CliError> {
    match slot {
        None => {
            *slot = Some(if arg == "-" {
                RawInput::Stdin
            } else {
                RawInput::File(PathBuf::from(arg))
            });
            Ok(())
        }
        Some(RawInput::File(_) | RawInput::Stdin) => Err(CliError::UnexpectedArgument { arg }),
        Some(_) => Err(CliError::ConflictingInputs),
    }
}

fn set_flag_input(slot: &mut Option<RawInput>, incoming: RawInput) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::ConflictingInputs);
    }
    *slot = Some(incoming);
    Ok(())
}

#[cfg(test)]
mod tests;
