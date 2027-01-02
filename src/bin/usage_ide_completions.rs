//! CLI entrypoint for generating and installing IDE-style completions, `--help` discovery,
//! and transparent `usage` CLI pass-through powered by [`jdx_err`].

mod cli_args;
mod cli_error;

use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use jdx_err::{PanicHook, Renderer};
use usage_ide_completions::{
    AppDiscoveryOptions, CompletionSpecSource, CompletionTarget, DiscoveredSpec,
    DiscoveredSpecSource, GenerateCompletionRequest, HelpDiscoverOptions, IdeTarget,
    InstallOutcome, InstallStatus, SpecDiscoveryMode, UsageCliDelegationOptions, UsageCliDelivery,
    UsageIdeCompletionsError, UsagePassthroughOptions, UsageShell, delegate_usage_cli_completion,
    discover_app_spec_with, discover_app_spec_with_mode, discover_script_spec, forward_usage_cli,
    generate_completion, install_completion, parse_help_text, render_from_help,
    render_from_help_app, render_from_script_file, render_from_usage_cmd, render_kdl_from_help,
    render_kdl_from_help_app, resolve_default_usage_bin,
};

use crate::cli_args::{
    AutoInstallCliRequest, CliAction, GenerateCliRequest, GenerateSpecInput, InputSource,
    OutputDestination, RenderRequest, TopLevelTarget, WrapperIdentity, parse_args,
};
pub(crate) use crate::cli_error::{
    AUTO_INSTALL_HELP_TEXT, CliError, GENERATE_HELP_TEXT, HELP_TEXT,
};

fn main() -> ExitCode {
    PanicHook::new()
        .app(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
        .issues_url("https://github.com/MustCodeAl/usage-ide-completions/issues")
        .install();

    match run() {
        Ok(code) => code,
        Err(err) => Renderer::new().handle_diagnostic_exit::<CliError>(Err(err)),
    }
}

fn run() -> Result<ExitCode, CliError> {
    let mut raw_args = std::env::args();
    let argv0 = raw_args.next();
    let identity = WrapperIdentity::detect_from_argv0(argv0.as_deref());

    match parse_args(raw_args, identity)? {
        CliAction::Help(text) => {
            write_stdout(text)?;
            Ok(ExitCode::SUCCESS)
        }
        CliAction::Version => {
            writeln!(
                io::stdout(),
                "{} {}",
                env!("CARGO_PKG_NAME"),
                env!("CARGO_PKG_VERSION")
            )
            .map_err(|source| CliError::WriteStdout { source })?;
            Ok(ExitCode::SUCCESS)
        }
        CliAction::ListTargets => {
            let mut stdout = io::stdout();
            for target in IdeTarget::ALL {
                writeln!(stdout, "{target}").map_err(|source| CliError::WriteStdout { source })?;
            }
            writeln!(stdout, "kdl").map_err(|source| CliError::WriteStdout { source })?;
            for shell in UsageShell::ALL {
                if *shell != UsageShell::Nu {
                    writeln!(stdout, "{shell}")
                        .map_err(|source| CliError::WriteStdout { source })?;
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        CliAction::Render(request) => {
            execute_render(request)?;
            Ok(ExitCode::SUCCESS)
        }
        CliAction::GenerateCompletion(request) => {
            execute_generate_completion(request)?;
            Ok(ExitCode::SUCCESS)
        }
        CliAction::AutoInstall(request) => {
            execute_auto_install(request)?;
            Ok(ExitCode::SUCCESS)
        }
        CliAction::Passthrough { usage_bin, args } => {
            let mut options = UsagePassthroughOptions::new();
            if let Some(bin) = usage_bin {
                options = options.with_usage_bin(bin);
            }
            let exit = forward_usage_cli(&args, &options)?;
            Ok(exit.to_exit_code())
        }
    }
}

fn execute_auto_install(request: AutoInstallCliRequest) -> Result<(), CliError> {
    for bin_name in request.bins {
        let gen_req = GenerateCliRequest {
            target: request.target,
            bin_name,
            source: GenerateSpecInput::AutoProbe {
                discovery_mode: request.discovery_mode,
                max_depth: request.help_max_depth,
            },
            usage_bin: request.usage_bin.clone(),
            delegation: request.delegation,
            output: OutputDestination::Install(request.overwrite),
        };
        execute_generate_completion(gen_req)?;
    }
    Ok(())
}

fn execute_render(request: RenderRequest) -> Result<(), CliError> {
    match request.target {
        TopLevelTarget::Ide(ide_target) => {
            let (bin_name, content) = render_top_level_ide(request.input, ide_target)?;
            deliver_ide_output(ide_target, &bin_name, &content, request.output)
        }
        TopLevelTarget::UsageKdl => {
            let kdl = render_top_level_kdl(request.input)?;
            match request.output {
                OutputDestination::Stdout => write_stdout(&kdl),
                OutputDestination::File(path) => write_output_file(&path, &kdl),
                OutputDestination::Install(_) => Err(CliError::Render(
                    UsageIdeCompletionsError::UnsupportedTargetOperation {
                        target: "kdl".to_owned(),
                        operation: "--install",
                    },
                )),
            }
        }
    }
}

fn execute_generate_completion(request: GenerateCliRequest) -> Result<(), CliError> {
    let (source, discovery_mode, help_opts) = resolve_generate_source(request.source)?;
    let usage_bin = request.usage_bin.unwrap_or_else(resolve_default_usage_bin);
    let mut gen_req = GenerateCompletionRequest::new(request.target, &request.bin_name, source)
        .with_usage_bin(&usage_bin)
        .with_delegation(request.delegation)
        .with_discovery_mode(discovery_mode)
        .with_help_options(help_opts.clone());
    if let OutputDestination::Install(policy) = request.output {
        gen_req = gen_req.with_overwrite(policy);
    }

    if let Some(shell) = gen_req.resolved_usage_shell()? {
        let delivery = match request.output {
            OutputDestination::Install(policy) => UsageCliDelivery::Install(policy),
            OutputDestination::Stdout | OutputDestination::File(_) => {
                UsageCliDelivery::CaptureStdout
            }
        };
        let opts =
            UsageCliDelegationOptions::new(shell, &request.bin_name, gen_req.source().clone())
                .with_usage_bin(&usage_bin)
                .with_discovery_mode(discovery_mode)
                .with_help_options(help_opts)
                .with_delivery(delivery);
        let generated = delegate_usage_cli_completion(&opts)?;
        write_stderr_notes(&generated.notes)?;
        return match request.output {
            OutputDestination::Install(_) => Ok(()),
            OutputDestination::Stdout => write_stdout(&generated.content),
            OutputDestination::File(path) => write_output_file(&path, &generated.content),
        };
    }

    let generated = generate_completion(&gen_req)?;
    write_stderr_notes(&generated.notes)?;
    match generated.target {
        CompletionTarget::Ide(ide_target) => deliver_ide_output(
            ide_target,
            &generated.bin_name,
            &generated.content,
            request.output,
        ),
        CompletionTarget::UsageKdl => match request.output {
            OutputDestination::Stdout => write_stdout(&generated.content),
            OutputDestination::File(path) => write_output_file(&path, &generated.content),
            OutputDestination::Install(_) => Err(CliError::Render(
                UsageIdeCompletionsError::UnsupportedTargetOperation {
                    target: "kdl".to_owned(),
                    operation: "--install",
                },
            )),
        },
        _ => Ok(()),
    }
}

fn resolve_generate_source(
    input: GenerateSpecInput,
) -> Result<(CompletionSpecSource, SpecDiscoveryMode, HelpDiscoverOptions), CliError> {
    match input {
        GenerateSpecInput::File(path) => Ok((
            CompletionSpecSource::File(path),
            SpecDiscoveryMode::AutoFallbackToHelp,
            HelpDiscoverOptions::new(),
        )),
        GenerateSpecInput::Stdin => Ok((
            CompletionSpecSource::InlineKdl(read_stdin_text()?),
            SpecDiscoveryMode::AutoFallbackToHelp,
            HelpDiscoverOptions::new(),
        )),
        GenerateSpecInput::UsageCmd { command, cache_key } => Ok((
            CompletionSpecSource::UsageCmd { command, cache_key },
            SpecDiscoveryMode::AutoFallbackToHelp,
            HelpDiscoverOptions::new(),
        )),
        GenerateSpecInput::HelpFile(path) => Ok((
            CompletionSpecSource::HelpFile(path),
            SpecDiscoveryMode::AutoFallbackToHelp,
            HelpDiscoverOptions::new(),
        )),
        GenerateSpecInput::HelpApp { program, max_depth } => {
            let mut options = HelpDiscoverOptions::new();
            if let Some(depth) = max_depth {
                options = options.with_max_depth(depth);
            }
            Ok((
                CompletionSpecSource::HelpApp { program, options },
                SpecDiscoveryMode::HelpOnly,
                HelpDiscoverOptions::new(),
            ))
        }
        GenerateSpecInput::AutoProbe {
            discovery_mode,
            max_depth,
        } => {
            let mut help_options = HelpDiscoverOptions::new();
            if let Some(depth) = max_depth {
                help_options = help_options.with_max_depth(depth);
            }
            Ok((
                CompletionSpecSource::AutoProbe,
                discovery_mode,
                help_options,
            ))
        }
    }
}

fn deliver_ide_output(
    target: IdeTarget,
    bin_name: &str,
    content: &str,
    output: OutputDestination,
) -> Result<(), CliError> {
    match output {
        OutputDestination::Stdout => write_stdout(content),
        OutputDestination::File(path) => write_output_file(&path, content),
        OutputDestination::Install(policy) => {
            let outcome = install_completion(target, bin_name, content, policy)?;
            report_install_outcome(&outcome)
        }
    }
}

fn report_install_outcome(outcome: &InstallOutcome) -> Result<(), CliError> {
    let mut msg = format!("installing to {}\n", outcome.path.display());
    if outcome.status == InstallStatus::Unchanged {
        msg.push_str("already up to date\n");
    }
    write_stderr_notes(&msg)
}

fn report_help_fallback(source: DiscoveredSpecSource, bin_name: &str) -> Result<(), CliError> {
    if source == DiscoveredSpecSource::HelpFallback {
        write_stderr_notes(&format!(
            "note: no Usage spec found for '{bin_name}'; synthesized completions from --help output\n"
        ))?;
    }
    Ok(())
}

fn write_stderr_notes(notes: &str) -> Result<(), CliError> {
    if notes.is_empty() {
        return Ok(());
    }
    match io::stderr().write_all(notes.as_bytes()) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(source) => Err(CliError::WriteStderr { source }),
    }
}

fn render_top_level_ide(
    input: InputSource,
    target: IdeTarget,
) -> Result<(String, String), CliError> {
    match input {
        InputSource::File(path) => {
            let kdl =
                fs::read_to_string(&path).map_err(|source| CliError::ReadFile { path, source })?;
            let rendered = DiscoveredSpec::from_kdl(&kdl)?.render(target)?;
            Ok((rendered.bin_name, rendered.content))
        }
        InputSource::Stdin => {
            let buf = read_stdin_text()?;
            let rendered = DiscoveredSpec::from_kdl(&buf)?.render(target)?;
            Ok((rendered.bin_name, rendered.content))
        }
        InputSource::App {
            program,
            spec_args,
            discovery_mode,
            max_depth,
        } => {
            let mut probe_opts = AppDiscoveryOptions::new();
            if let Some(args) = spec_args {
                probe_opts = probe_opts.with_spec_args(args);
            }
            let mut help_opts = HelpDiscoverOptions::new();
            if let Some(depth) = max_depth {
                help_opts = help_opts.with_max_depth(depth);
            }
            let discovered =
                discover_app_spec_with_mode(&program, discovery_mode, &probe_opts, &help_opts)?;
            report_help_fallback(discovered.source, &discovered.spec.bin_name)?;
            let rendered = discovered.render(target)?;
            Ok((rendered.bin_name, rendered.content))
        }
        InputSource::UsageCmd(cmd) => {
            let rendered = render_from_usage_cmd(&cmd, None, target)?;
            Ok((rendered.bin_name, rendered.content))
        }
        InputSource::Script(path) => {
            let rendered = render_from_script_file(&path, target)?;
            Ok((rendered.bin_name, rendered.content))
        }
        InputSource::HelpApp { program, max_depth } => {
            let mut options = HelpDiscoverOptions::new();
            if let Some(depth) = max_depth {
                options = options.with_max_depth(depth);
            }
            let rendered = render_from_help_app(&program, target, &options)?;
            Ok((rendered.bin_name, rendered.content))
        }
        InputSource::HelpFile(path) => {
            let text = fs::read_to_string(&path).map_err(|source| CliError::ReadFile {
                path: path.clone(),
                source,
            })?;
            let bin = resolve_help_file_bin(&path, &text);
            Ok((bin.clone(), render_from_help(&bin, &text, target)))
        }
    }
}

fn render_top_level_kdl(input: InputSource) -> Result<String, CliError> {
    match input {
        InputSource::File(path) => {
            let kdl =
                fs::read_to_string(&path).map_err(|source| CliError::ReadFile { path, source })?;
            Ok(DiscoveredSpec::from_kdl(&kdl)?.raw_kdl)
        }
        InputSource::Stdin => {
            let buf = read_stdin_text()?;
            Ok(DiscoveredSpec::from_kdl(&buf)?.raw_kdl)
        }
        InputSource::App {
            program,
            spec_args,
            discovery_mode,
            max_depth,
        } => {
            let mut probe_opts = AppDiscoveryOptions::new();
            if let Some(args) = spec_args {
                probe_opts = probe_opts.with_spec_args(args);
            }
            let mut help_opts = HelpDiscoverOptions::new();
            if let Some(depth) = max_depth {
                help_opts = help_opts.with_max_depth(depth);
            }
            let discovered =
                discover_app_spec_with_mode(&program, discovery_mode, &probe_opts, &help_opts)?;
            report_help_fallback(discovered.source, &discovered.spec.bin_name)?;
            Ok(discovered.spec.raw_kdl)
        }
        InputSource::UsageCmd(cmd) => {
            let parsed = usage_ide_completions::UsageCommandSpec::parse(&cmd)?;
            let options = AppDiscoveryOptions::new().with_spec_args(parsed.args().iter().cloned());
            Ok(discover_app_spec_with(parsed.program(), &options)?.raw_kdl)
        }
        InputSource::Script(path) => Ok(discover_script_spec(&path)?.raw_kdl),
        InputSource::HelpApp { program, max_depth } => {
            let mut options = HelpDiscoverOptions::new();
            if let Some(depth) = max_depth {
                options = options.with_max_depth(depth);
            }
            Ok(render_kdl_from_help_app(&program, &options)?.raw_kdl)
        }
        InputSource::HelpFile(path) => {
            let text = fs::read_to_string(&path).map_err(|source| CliError::ReadFile {
                path: path.clone(),
                source,
            })?;
            let bin = resolve_help_file_bin(&path, &text);
            Ok(render_kdl_from_help(&bin, &text))
        }
    }
}

fn resolve_help_file_bin(path: &Path, help_text: &str) -> String {
    let inferred = parse_help_text("", help_text).bin;
    if inferred != "cli" {
        return inferred;
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or(inferred, ToOwned::to_owned)
}

fn read_stdin_text() -> Result<String, CliError> {
    let mut buf = String::new();
    io::stdin()
        .read_to_string(&mut buf)
        .map_err(|source| CliError::ReadStdin { source })?;
    Ok(buf)
}

fn write_stdout(content: &str) -> Result<(), CliError> {
    io::stdout()
        .write_all(content.as_bytes())
        .map_err(|source| CliError::WriteStdout { source })
}

fn write_output_file(path: &Path, content: &str) -> Result<(), CliError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| CliError::CreateDir {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(path, content).map_err(|source| CliError::WriteFile {
        path: path.to_path_buf(),
        source,
    })
}
