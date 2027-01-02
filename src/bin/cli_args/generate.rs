//! Subcommand parser for `usage-ide-completions generate completion` and transparent `generate`
//! pass-through to `usage`.

use std::iter::Peekable;
use std::path::PathBuf;

use usage_ide_completions::{
    CompletionTarget, DelegationMode, OverwritePolicy, SpecDiscoveryMode, UsageIdeCompletionsError,
};

use super::{
    ArgMode, CliAction, GenerateCliRequest, GenerateSpecInput, OutputDestination, OutputMode,
    OutputOptions, parse_help_max_depth, split_flag, take_value,
};
use crate::{CliError, GENERATE_HELP_TEXT};

struct GenerateParseState {
    positionals: Vec<String>,
    from_help_pos_idx: Option<usize>,
    source: Option<GenerateSpecInput>,
    cache_key: Option<String>,
    discovery_mode: Option<SpecDiscoveryMode>,
    help_max_depth: Option<usize>,
    usage_bin: Option<String>,
    delegation: DelegationMode,
    output: OutputOptions,
    arg_mode: ArgMode,
}

pub(crate) fn parse_generate_subcommand(
    leading_usage_bin: Option<String>,
    first_word: &str,
    args: &mut Peekable<impl Iterator<Item = String>>,
) -> Result<CliAction, CliError> {
    match args.next() {
        Some(sub)
            if matches!(
                sub.as_str(),
                "completion" | "c" | "complete" | "completions"
            ) =>
        {
            parse_generate_completion(leading_usage_bin, args)
        }
        Some(sub) if matches!(sub.as_str(), "-h" | "--help") => {
            Ok(CliAction::Help(GENERATE_HELP_TEXT))
        }
        Some(other) => {
            let mut forwarded = vec![first_word.to_owned(), other];
            forwarded.extend(args);
            Ok(CliAction::Passthrough {
                usage_bin: leading_usage_bin,
                args: forwarded,
            })
        }
        None => Err(CliError::MissingSubcommand {
            parent: "generate",
            expected: "completion",
        }),
    }
}

fn parse_generate_completion(
    leading_usage_bin: Option<String>,
    args: &mut Peekable<impl Iterator<Item = String>>,
) -> Result<CliAction, CliError> {
    let mut state = GenerateParseState {
        positionals: Vec::new(),
        from_help_pos_idx: None,
        source: None,
        cache_key: None,
        discovery_mode: None,
        help_max_depth: None,
        usage_bin: leading_usage_bin,
        delegation: DelegationMode::Auto,
        output: OutputOptions::new(),
        arg_mode: ArgMode::Normal,
    };

    while let Some(arg) = args.next() {
        if state.arg_mode == ArgMode::PositionalOnly || !arg.starts_with('-') || arg == "-" {
            state.positionals.push(arg);
            continue;
        }
        if arg == "--" {
            state.arg_mode = ArgMode::PositionalOnly;
            continue;
        }
        if let Some(early) = parse_generate_flag(&mut state, arg, args)? {
            return Ok(early);
        }
    }

    finalize_generate(state).map(CliAction::GenerateCompletion)
}

fn parse_generate_flag(
    state: &mut GenerateParseState,
    arg: String,
    args: &mut Peekable<impl Iterator<Item = String>>,
) -> Result<Option<CliAction>, CliError> {
    let (flag, inline) = split_flag(&arg);
    match (flag, inline) {
        ("-h" | "--help", None) => return Ok(Some(CliAction::Help(GENERATE_HELP_TEXT))),
        ("-V" | "--version", None) => return Ok(Some(CliAction::Version)),
        ("--install", None) => state.output.mode = OutputMode::Install,
        ("--force", None) => state.output.overwrite = OverwritePolicy::Force,
        ("--via-usage", None) => state.delegation = DelegationMode::ViaUsageCli,
        ("--no-help-fallback", None) => {
            state.discovery_mode = Some(SpecDiscoveryMode::UsageSpecOnly);
        }
        ("--from-help", None) => {
            if args.peek().is_some_and(|next| !next.starts_with('-')) {
                state.from_help_pos_idx = Some(state.positionals.len());
            }
            set_source(
                &mut state.source,
                GenerateSpecInput::HelpApp {
                    program: None,
                    max_depth: None,
                },
            )?;
        }
        ("--from-help", Some(prog)) => {
            if prog.is_empty() {
                return Err(CliError::MissingFlagValue {
                    flag: "--from-help",
                });
            }
            set_source(
                &mut state.source,
                GenerateSpecInput::HelpApp {
                    program: Some(prog.to_owned()),
                    max_depth: None,
                },
            )?;
        }
        ("--help-file", val) => {
            let path = PathBuf::from(take_value(val, args, "--help-file")?);
            set_source(&mut state.source, GenerateSpecInput::HelpFile(path))?;
        }
        ("--help-max-depth", val) => {
            state.help_max_depth = Some(parse_help_max_depth(&take_value(
                val,
                args,
                "--help-max-depth",
            )?)?);
        }
        ("-o" | "--out", val) => {
            state.output.out_path = Some(PathBuf::from(take_value(val, args, "--out")?));
        }
        ("-f" | "--file", val) => {
            let raw = take_value(val, args, "--file")?;
            let src = if raw == "-" {
                GenerateSpecInput::Stdin
            } else {
                GenerateSpecInput::File(PathBuf::from(raw))
            };
            set_source(&mut state.source, src)?;
        }
        ("--usage-cmd", val) => {
            let command = take_value(val, args, "--usage-cmd")?;
            set_source(
                &mut state.source,
                GenerateSpecInput::UsageCmd {
                    command,
                    cache_key: None,
                },
            )?;
        }
        ("--cache-key", val) => {
            state.cache_key = Some(take_value(val, args, "--cache-key")?);
        }
        ("--usage-bin", val) => {
            state.usage_bin = Some(take_value(val, args, "--usage-bin")?);
        }
        _ => return Err(CliError::UnknownFlag { flag: arg }),
    }
    Ok(None)
}

fn set_source(
    slot: &mut Option<GenerateSpecInput>,
    incoming: GenerateSpecInput,
) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::ConflictingInputs);
    }
    *slot = Some(incoming);
    Ok(())
}

fn finalize_generate(mut state: GenerateParseState) -> Result<GenerateCliRequest, CliError> {
    let output = state.output.finalize()?;
    if state.positionals.len() == 3
        && let Some(idx) = state.from_help_pos_idx
        && let Some(GenerateSpecInput::HelpApp { program, .. }) = state.source.as_mut()
    {
        *program = Some(state.positionals.remove(idx));
    }

    let mut pos = state.positionals.into_iter();
    let target_raw = pos
        .next()
        .ok_or(CliError::MissingPositional { name: "<TARGET>" })?;
    let bin_name = pos
        .next()
        .ok_or(CliError::MissingPositional { name: "<BIN>" })?;
    if let Some(extra) = pos.next() {
        return Err(CliError::UnexpectedArgument { arg: extra });
    }

    let target = CompletionTarget::parse(&target_raw)?;
    if state.delegation == DelegationMode::ViaUsageCli {
        let _ = target.into_usage_shell()?;
    }
    if target == CompletionTarget::UsageKdl && matches!(output, OutputDestination::Install(_)) {
        return Err(CliError::Render(
            UsageIdeCompletionsError::UnsupportedTargetOperation {
                target: target.as_str().to_owned(),
                operation: "--install",
            },
        ));
    }

    let source = finalize_generate_source(
        state.source,
        state.cache_key,
        state.discovery_mode,
        state.help_max_depth,
    )?;

    Ok(GenerateCliRequest {
        target,
        bin_name,
        source,
        usage_bin: state.usage_bin,
        delegation: state.delegation,
        output,
    })
}

fn finalize_generate_source(
    raw_source: Option<GenerateSpecInput>,
    cache_key: Option<String>,
    discovery_mode: Option<SpecDiscoveryMode>,
    help_max_depth: Option<usize>,
) -> Result<GenerateSpecInput, CliError> {
    let source = match raw_source {
        Some(explicit) => {
            if discovery_mode.is_some() {
                return Err(CliError::NoHelpFallbackRequiresAutoDiscovery);
            }
            explicit
        }
        None => GenerateSpecInput::AutoProbe {
            discovery_mode: discovery_mode.unwrap_or(SpecDiscoveryMode::AutoFallbackToHelp),
            max_depth: None,
        },
    };

    let source = match (source, cache_key) {
        (GenerateSpecInput::UsageCmd { command, .. }, key) => GenerateSpecInput::UsageCmd {
            command,
            cache_key: key,
        },
        (_, Some(_)) => return Err(CliError::CacheKeyRequiresUsageCmd),
        (other, None) => other,
    };

    match (source, help_max_depth) {
        (GenerateSpecInput::HelpApp { program, .. }, max_depth) => {
            Ok(GenerateSpecInput::HelpApp { program, max_depth })
        }
        (
            GenerateSpecInput::AutoProbe {
                discovery_mode: SpecDiscoveryMode::AutoFallbackToHelp,
                ..
            },
            max_depth,
        ) => Ok(GenerateSpecInput::AutoProbe {
            discovery_mode: SpecDiscoveryMode::AutoFallbackToHelp,
            max_depth,
        }),
        (_, Some(_)) => Err(CliError::HelpMaxDepthRequiresFromHelp),
        (other, None) => Ok(other),
    }
}
