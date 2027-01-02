//! Unit tests for CLI argument parsing and `usage` pass-through routing.

use std::path::PathBuf;

use usage_ide_completions::{
    CompletionTarget, DelegationMode, IdeTarget, OverwritePolicy, SpecDiscoveryMode, UsageShell,
};

use super::{
    AutoInstallCliRequest, CliAction, CliError, GenerateCliRequest, GenerateSpecInput, InputSource,
    OutputDestination, RenderRequest, TopLevelTarget, WrapperIdentity, parse_args,
};

fn parse(args: &[&str]) -> Result<CliAction, CliError> {
    parse_args(
        args.iter().map(|s| (*s).to_owned()),
        WrapperIdentity::Standalone,
    )
}

#[test]
fn parses_equals_syntax_stdin_dash_and_double_dash() {
    let eq = parse(&["--target=carapace", "--out=out.yaml", "-"])
        .expect("equals syntax and stdin dash should parse");
    assert_eq!(
        eq,
        CliAction::Render(RenderRequest {
            target: TopLevelTarget::Ide(IdeTarget::Carapace),
            input: InputSource::Stdin,
            output: OutputDestination::File(PathBuf::from("out.yaml")),
        }),
        "parsed request should match equals-form flags and stdin"
    );

    let dash_file = parse(&["-t=nu", "--", "-spec.usage.kdl"])
        .expect("double dash should allow leading-hyphen filename");
    assert_eq!(
        dash_file,
        CliAction::Render(RenderRequest {
            target: TopLevelTarget::Ide(IdeTarget::Nushell),
            input: InputSource::File(PathBuf::from("-spec.usage.kdl")),
            output: OutputDestination::Stdout,
        }),
        "filename after `--` should be treated as a file path"
    );
}

#[test]
fn parses_from_help_kdl_target_and_generate_completion() {
    let help_req = parse(&[
        "--from-help",
        "git",
        "--help-max-depth",
        "2",
        "--target",
        "kdl",
    ])
    .expect("--from-help with --help-max-depth and --target kdl should parse");
    assert_eq!(
        help_req,
        CliAction::Render(RenderRequest {
            target: TopLevelTarget::UsageKdl,
            input: InputSource::HelpApp {
                program: "git".to_owned(),
                max_depth: Some(2),
            },
            output: OutputDestination::Stdout,
        }),
        "--from-help request should capture program, depth, and kdl target"
    );

    let gen_help = parse(&[
        "generate",
        "completion",
        "bash",
        "mytool",
        "--from-help=/tmp/mytool",
        "--help-max-depth=1",
    ])
    .expect("generate completion with --from-help= should parse");
    assert_eq!(
        gen_help,
        CliAction::GenerateCompletion(GenerateCliRequest {
            target: CompletionTarget::UsageShell(UsageShell::Bash),
            bin_name: "mytool".to_owned(),
            source: GenerateSpecInput::HelpApp {
                program: Some("/tmp/mytool".to_owned()),
                max_depth: Some(1),
            },
            usage_bin: None,
            delegation: DelegationMode::Auto,
            output: OutputDestination::Stdout,
        }),
        "generate completion should parse --from-help=<prog> and --help-max-depth"
    );

    let gen_help_spaced = parse(&[
        "generate",
        "completion",
        "warp",
        "mytool",
        "--from-help",
        "/tmp/mytool",
    ])
    .expect("generate completion with space-separated --from-help <BIN> should parse");
    assert_eq!(
        gen_help_spaced,
        CliAction::GenerateCompletion(GenerateCliRequest {
            target: CompletionTarget::Ide(IdeTarget::Warp),
            bin_name: "mytool".to_owned(),
            source: GenerateSpecInput::HelpApp {
                program: Some("/tmp/mytool".to_owned()),
                max_depth: None,
            },
            usage_bin: None,
            delegation: DelegationMode::Auto,
            output: OutputDestination::Stdout,
        }),
        "space-separated --from-help <BIN> must capture explicit program"
    );

    let gen_help_bare = parse(&["generate", "completion", "--from-help", "kdl", "mytool"])
        .expect("bare --from-help before <TARGET> <BIN> should parse");
    assert_eq!(
        gen_help_bare,
        CliAction::GenerateCompletion(GenerateCliRequest {
            target: CompletionTarget::UsageKdl,
            bin_name: "mytool".to_owned(),
            source: GenerateSpecInput::HelpApp {
                program: None,
                max_depth: None,
            },
            usage_bin: None,
            delegation: DelegationMode::Auto,
            output: OutputDestination::Stdout,
        }),
        "bare --from-help before <TARGET> <BIN> must default program to <BIN>"
    );

    let via_usage = parse(&["g", "c", "nu", "mycli", "--via-usage", "-f=-"])
        .expect("g c nu --via-usage should parse");
    assert_eq!(
        via_usage,
        CliAction::GenerateCompletion(GenerateCliRequest {
            target: CompletionTarget::Ide(IdeTarget::Nushell),
            bin_name: "mycli".to_owned(),
            source: GenerateSpecInput::Stdin,
            usage_bin: None,
            delegation: DelegationMode::ViaUsageCli,
            output: OutputDestination::Stdout,
        }),
        "g c nu --via-usage should preserve DelegationMode::ViaUsageCli"
    );
}

#[test]
fn routes_usage_passthrough_commands_and_wrapper_version() {
    let lint = parse(&["--usage-bin=/tmp/real-usage", "lint", "spec.usage.kdl"])
        .expect("lint should route to passthrough");
    assert_eq!(
        lint,
        CliAction::Passthrough {
            usage_bin: Some("/tmp/real-usage".to_owned()),
            args: vec!["lint".to_owned(), "spec.usage.kdl".to_owned()],
        },
        "leading --usage-bin plus lint should route to Passthrough"
    );

    let gen_sdk = parse(&["generate", "sdk", "--lang", "rust"])
        .expect("generate sdk should route to passthrough");
    assert_eq!(
        gen_sdk,
        CliAction::Passthrough {
            usage_bin: None,
            args: vec![
                "generate".to_owned(),
                "sdk".to_owned(),
                "--lang".to_owned(),
                "rust".to_owned(),
            ],
        },
        "non-completion generate subcommand must forward transparently"
    );

    let wrapped_version = parse_args(vec!["--version".to_owned()], WrapperIdentity::UsageAlias)
        .expect("wrapped --version should route to passthrough");
    assert_eq!(
        wrapped_version,
        CliAction::Passthrough {
            usage_bin: None,
            args: vec!["--version".to_owned()],
        },
        "when invoked as `usage`, --version forwards to real usage"
    );
    assert_eq!(
        parse(&["--version"]).expect("standalone --version"),
        CliAction::Version,
        "standalone --version prints own version"
    );
}

#[test]
fn rejects_invalid_flags_and_modifier_combinations() {
    assert!(
        matches!(parse(&["--force"]), Err(CliError::ForceRequiresInstall)),
        "--force without --install must error"
    );
    assert!(
        matches!(
            parse(&["--help-max-depth", "2", "spec.kdl"]),
            Err(CliError::HelpMaxDepthRequiresFromHelp)
        ),
        "--help-max-depth without --from-help must error"
    );
    assert!(
        matches!(
            parse(&["--from-help", "git", "--help-max-depth", "abc"]),
            Err(CliError::InvalidFlagValue {
                flag: "--help-max-depth",
                ..
            })
        ),
        "non-numeric --help-max-depth must error"
    );
    assert!(
        matches!(
            parse(&["--from-help", "git", "--target", "kdl", "--install"]),
            Err(CliError::Render(_))
        ),
        "--target kdl cannot be combined with --install"
    );
    assert!(
        matches!(
            parse(&["--from-app", "mise", "--install", "--force", "-o", "out.ts"]),
            Err(CliError::ConflictingOutput)
        ),
        "--install combined with -o must error"
    );
    assert_eq!(
        parse(&[
            "--from-app",
            "mise",
            "--target=warp",
            "--install",
            "--force"
        ])
        .expect("forced install parses"),
        CliAction::Render(RenderRequest {
            target: TopLevelTarget::Ide(IdeTarget::Warp),
            input: InputSource::App {
                program: "mise".to_owned(),
                spec_args: None,
                discovery_mode: SpecDiscoveryMode::AutoFallbackToHelp,
                max_depth: None,
            },
            output: OutputDestination::Install(OverwritePolicy::Force),
        }),
        "top-level --install --force parses cleanly"
    );
}

#[test]
fn parses_zero_flag_generate_no_help_fallback_and_auto_install() {
    let zero_flag_bash = parse(&["generate", "completion", "bash", "mycli"])
        .expect("zero-flag generate completion bash must parse");
    assert_eq!(
        zero_flag_bash,
        CliAction::GenerateCompletion(GenerateCliRequest {
            target: CompletionTarget::UsageShell(UsageShell::Bash),
            bin_name: "mycli".to_owned(),
            source: GenerateSpecInput::AutoProbe {
                discovery_mode: SpecDiscoveryMode::AutoFallbackToHelp,
                max_depth: None,
            },
            usage_bin: None,
            delegation: DelegationMode::Auto,
            output: OutputDestination::Stdout,
        }),
        "zero-flag generate completion must default to AutoFallbackToHelp"
    );

    let strict_app = parse(&["--from-app", "mise", "--no-help-fallback"])
        .expect("--from-app --no-help-fallback must parse");
    assert_eq!(
        strict_app,
        CliAction::Render(RenderRequest {
            target: TopLevelTarget::Ide(IdeTarget::Warp),
            input: InputSource::App {
                program: "mise".to_owned(),
                spec_args: None,
                discovery_mode: SpecDiscoveryMode::UsageSpecOnly,
                max_depth: None,
            },
            output: OutputDestination::Stdout,
        }),
        "--no-help-fallback must set UsageSpecOnly"
    );

    let auto = parse(&[
        "auto-install",
        "warp",
        "rg",
        "fd",
        "--force",
        "--help-max-depth=2",
    ])
    .expect("auto-install with multiple binaries must parse");
    assert_eq!(
        auto,
        CliAction::AutoInstall(AutoInstallCliRequest {
            target: CompletionTarget::Ide(IdeTarget::Warp),
            bins: vec!["rg".to_owned(), "fd".to_owned()],
            discovery_mode: SpecDiscoveryMode::AutoFallbackToHelp,
            help_max_depth: Some(2),
            usage_bin: None,
            delegation: DelegationMode::Auto,
            overwrite: OverwritePolicy::Force,
        }),
        "auto-install must capture target, multiple binaries, depth, and force"
    );

    assert!(
        matches!(
            parse(&["--no-help-fallback", "spec.kdl"]),
            Err(CliError::NoHelpFallbackRequiresAutoDiscovery)
        ),
        "--no-help-fallback with a file input must error"
    );
    assert!(
        matches!(parse(&["auto", "kdl", "rg"]), Err(CliError::Render(_))),
        "auto-install with non-installable kdl target must error"
    );
}
