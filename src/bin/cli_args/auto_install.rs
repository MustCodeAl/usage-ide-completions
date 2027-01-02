//! Subcommand parser for `usage-ide-completions auto-install <TARGET> <BIN>...`.

use std::iter::Peekable;

use usage_ide_completions::{
    CompletionTarget, DelegationMode, OverwritePolicy, SpecDiscoveryMode, UsageIdeCompletionsError,
};

use super::{
    ArgMode, AutoInstallCliRequest, CliAction, parse_help_max_depth, split_flag, take_value,
};
use crate::{AUTO_INSTALL_HELP_TEXT, CliError};

struct AutoInstallParseState {
    target_str: Option<String>,
    bins: Vec<String>,
    discovery_mode: SpecDiscoveryMode,
    help_max_depth: Option<usize>,
    usage_bin: Option<String>,
    delegation: DelegationMode,
    overwrite: OverwritePolicy,
    arg_mode: ArgMode,
}

pub(crate) fn parse_auto_install(
    leading_usage_bin: Option<String>,
    args: &mut Peekable<impl Iterator<Item = String>>,
) -> Result<CliAction, CliError> {
    let mut state = AutoInstallParseState {
        target_str: None,
        bins: Vec::new(),
        discovery_mode: SpecDiscoveryMode::AutoFallbackToHelp,
        help_max_depth: None,
        usage_bin: leading_usage_bin,
        delegation: DelegationMode::Auto,
        overwrite: OverwritePolicy::PreserveForeign,
        arg_mode: ArgMode::Normal,
    };

    while let Some(arg) = args.next() {
        if state.arg_mode == ArgMode::PositionalOnly || !arg.starts_with('-') || arg == "-" {
            if state.target_str.is_none() {
                state.target_str = Some(arg);
            } else {
                state.bins.push(arg);
            }
            continue;
        }
        if arg == "--" {
            state.arg_mode = ArgMode::PositionalOnly;
            continue;
        }
        if let Some(early) = parse_auto_install_flag(&mut state, arg, args)? {
            return Ok(early);
        }
    }

    finalize_auto_install(state).map(CliAction::AutoInstall)
}

fn parse_auto_install_flag(
    state: &mut AutoInstallParseState,
    arg: String,
    args: &mut Peekable<impl Iterator<Item = String>>,
) -> Result<Option<CliAction>, CliError> {
    let (flag, inline) = split_flag(&arg);
    match (flag, inline) {
        ("-h" | "--help", None) => return Ok(Some(CliAction::Help(AUTO_INSTALL_HELP_TEXT))),
        ("-V" | "--version", None) => return Ok(Some(CliAction::Version)),
        ("--force", None) => state.overwrite = OverwritePolicy::Force,
        ("--via-usage", None) => state.delegation = DelegationMode::ViaUsageCli,
        ("--no-help-fallback", None) => state.discovery_mode = SpecDiscoveryMode::UsageSpecOnly,
        ("--help-max-depth", val) => {
            state.help_max_depth = Some(parse_help_max_depth(&take_value(
                val,
                args,
                "--help-max-depth",
            )?)?);
        }
        ("--usage-bin", val) => {
            state.usage_bin = Some(take_value(val, args, "--usage-bin")?);
        }
        _ => return Err(CliError::UnknownFlag { flag: arg }),
    }
    Ok(None)
}

fn finalize_auto_install(state: AutoInstallParseState) -> Result<AutoInstallCliRequest, CliError> {
    let target_raw = state
        .target_str
        .ok_or(CliError::MissingPositional { name: "<TARGET>" })?;
    if state.bins.is_empty() {
        return Err(CliError::MissingPositional { name: "<BIN>" });
    }
    let target = CompletionTarget::parse(&target_raw)?;
    if target == CompletionTarget::UsageKdl {
        return Err(CliError::Render(
            UsageIdeCompletionsError::UnsupportedTargetOperation {
                target: target.as_str().to_owned(),
                operation: "auto-install",
            },
        ));
    }
    if state.delegation == DelegationMode::ViaUsageCli {
        let _ = target.into_usage_shell()?;
    }
    if state.discovery_mode == SpecDiscoveryMode::UsageSpecOnly && state.help_max_depth.is_some() {
        return Err(CliError::HelpMaxDepthRequiresFromHelp);
    }

    Ok(AutoInstallCliRequest {
        target,
        bins: state.bins,
        discovery_mode: state.discovery_mode,
        help_max_depth: state.help_max_depth,
        usage_bin: state.usage_bin,
        delegation: state.delegation,
        overwrite: state.overwrite,
    })
}
