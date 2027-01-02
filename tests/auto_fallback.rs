//! Integration tests for automatic Usage spec -> `--help` fallback discovery across library APIs
//! and CLI commands (`--from-app`, zero-flag `generate completion`, `auto-install`, and
//! `--no-help-fallback`).

#[cfg(all(feature = "kdl", unix))]
mod library_auto_fallback {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};

    use usage_ide_completions::{
        AppDiscoveryOptions, CompletionSpecSource, CompletionTarget, DiscoveredSpecSource,
        GenerateCompletionRequest, HelpDiscoverOptions, IdeTarget, SpecDiscoveryMode,
        UsageIdeCompletionsError, UsageShell, discover_app_spec_with_fallback,
        discover_app_spec_with_mode, generate_completion, render_from_app_auto,
    };

    fn write_exec(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write executable script");
        let mut perms = std::fs::metadata(&path).expect("stat script").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod +x script");
        path
    }

    #[test]
    fn native_usage_spec_binary_uses_usage_spec_without_help_fallback() {
        let tmp = tempfile::tempdir().expect("tempdir for native usage binary");
        let log_path = tmp.path().join("calls.log");
        let cli = write_exec(
            tmp.path(),
            "native-cli",
            &format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\nif [ \"$1\" = \"__usage_spec__\" ]; then\n  printf 'name \"native-cli\"\\nbin \"native-cli\"\\ncmd \"audit\" help=\"Run audit\"\\n'\n  exit 0\nfi\nexit 1\n",
                log_path.display()
            ),
        );

        let discovered = discover_app_spec_with_fallback(
            &cli,
            &AppDiscoveryOptions::new(),
            &HelpDiscoverOptions::new(),
        )
        .expect("native usage binary should succeed");
        assert_eq!(
            discovered.source,
            DiscoveredSpecSource::UsageSpec,
            "native Usage binary must report DiscoveredSpecSource::UsageSpec"
        );
        assert_eq!(
            discovered.spec.probe_used,
            vec!["__usage_spec__".to_owned()],
            "should succeed on canonical __usage_spec__ probe"
        );
        let log = std::fs::read_to_string(&log_path).expect("read invocation log");
        assert_eq!(
            log.lines().collect::<Vec<_>>(),
            vec!["__usage_spec__"],
            "must not invoke --help when native Usage spec succeeded"
        );

        let rendered = render_from_app_auto(&cli, IdeTarget::Warp)
            .expect("render_from_app_auto should succeed");
        assert!(
            rendered.content.contains("\"audit\""),
            "rendered Warp spec must include audit subcommand"
        );
    }

    #[test]
    fn help_only_binary_falls_back_automatically_and_honors_discovery_modes() {
        let tmp = tempfile::tempdir().expect("tempdir for help-only binary");
        let cli = write_exec(
            tmp.path(),
            "plain-cli",
            r#"#!/bin/sh
if [ "$1" = "--help" ]; then
  printf 'Plain CLI without usage spec\n\nUsage: plain-cli [OPTIONS] <COMMAND>\n\nCommands:\n  scan  Scan files\n\nOptions:\n  -q, --quiet  Quiet mode\n'
  exit 0
elif [ "$1" = "scan" ] && [ "$2" = "--help" ]; then
  printf 'Usage: plain-cli scan [OPTIONS]\n\nOptions:\n  --deep  Deep scan\n'
  exit 0
fi
exit 2
"#,
        );

        let discovered = discover_app_spec_with_fallback(
            &cli,
            &AppDiscoveryOptions::new(),
            &HelpDiscoverOptions::new().with_max_depth(2),
        )
        .expect("help-only binary should succeed via automatic fallback");
        assert_eq!(
            discovered.source,
            DiscoveredSpecSource::HelpFallback,
            "help-only binary must report DiscoveredSpecSource::HelpFallback"
        );
        assert_eq!(
            discovered.spec.bin_name, "plain-cli",
            "fallback spec must preserve executable basename"
        );
        assert!(
            discovered.spec.raw_kdl.contains("cmd scan")
                && discovered.spec.raw_kdl.contains("--deep"),
            "fallback KDL must include recursively discovered subcommand flags"
        );

        let auto_warp = render_from_app_auto(&cli, IdeTarget::Warp)
            .expect("render_from_app_auto must render help-only binary");
        assert!(
            auto_warp.content.contains("name: \"plain-cli\"")
                && auto_warp.content.contains("\"--deep\""),
            "render_from_app_auto output must contain synthesized command tree"
        );

        let strict_err = discover_app_spec_with_mode(
            &cli,
            SpecDiscoveryMode::UsageSpecOnly,
            &AppDiscoveryOptions::new(),
            &HelpDiscoverOptions::new(),
        )
        .expect_err("UsageSpecOnly must reject help-only binary");
        assert!(
            matches!(
                strict_err,
                UsageIdeCompletionsError::AppDiscoveryFailed { .. }
            ),
            "UsageSpecOnly must fail with AppDiscoveryFailed"
        );

        let help_only = discover_app_spec_with_mode(
            &cli,
            SpecDiscoveryMode::HelpOnly,
            &AppDiscoveryOptions::new(),
            &HelpDiscoverOptions::new(),
        )
        .expect("HelpOnly mode must succeed");
        assert_eq!(
            help_only.source,
            DiscoveredSpecSource::HelpFallback,
            "HelpOnly must report HelpFallback"
        );
    }

    #[test]
    fn generate_completion_auto_probe_delegates_shell_via_help_fallback() {
        let tmp = tempfile::tempdir().expect("tempdir for shell auto-probe fallback");
        let cli = write_exec(
            tmp.path(),
            "legacy-cli",
            r#"#!/bin/sh
if [ "$1" = "--help" ]; then
  printf 'Usage: legacy-cli [OPTIONS]\n\nOptions:\n  -v, --verbose  Verbose output\n'
  exit 0
fi
exit 1
"#,
        );
        let piped_kdl = tmp.path().join("piped.kdl");
        let captured_args = tmp.path().join("args.txt");
        let fake_usage = write_exec(
            tmp.path(),
            "fake-usage",
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\ncat > '{}'\nprintf '# bash completion for legacy-cli\\n'\n",
                captured_args.display(),
                piped_kdl.display()
            ),
        );

        let req = GenerateCompletionRequest::new(
            CompletionTarget::UsageShell(UsageShell::Bash),
            cli.to_str().expect("utf8 cli path"),
            CompletionSpecSource::AutoProbe,
        )
        .with_usage_bin(fake_usage.to_str().expect("utf8 fake usage path"));
        let generated = generate_completion(&req)
            .expect("zero-source shell generation must fall back to --help and pipe KDL");
        assert!(
            generated
                .content
                .contains("# bash completion for legacy-cli"),
            "stdout content must be pure shell completion output"
        );
        assert!(
            generated
                .notes
                .contains("synthesized completions from --help"),
            "fallback note must be recorded in GeneratedCompletion::notes: {}",
            generated.notes
        );
        let args_text = std::fs::read_to_string(&captured_args).expect("read usage args");
        assert!(
            args_text.contains("generate\ncompletion\nbash\nlegacy-cli\n--file\n-"),
            "delegated usage must receive clean bin name and `--file -`: {args_text}"
        );
        let kdl_text = std::fs::read_to_string(&piped_kdl).expect("read piped KDL");
        assert!(
            kdl_text.contains("--verbose"),
            "piped KDL must include flags parsed from --help"
        );
    }
}

#[cfg(all(feature = "cli", unix))]
mod cli_auto_fallback {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn write_exec(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write fake cli");
        let mut perms = std::fs::metadata(&path)
            .expect("stat fake cli")
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod +x fake cli");
        path
    }

    fn help_only_script() -> &'static str {
        r#"#!/bin/sh
if [ "$1" = "--help" ]; then
  printf 'Help-only utility\n\nUsage: helponly [OPTIONS] <COMMAND>\n\nCommands:\n  sync  Sync data\n\nOptions:\n  --dry-run  Preview actions\n'
  exit 0
elif [ "$1" = "sync" ] && [ "$2" = "--help" ]; then
  printf 'Usage: helponly sync [OPTIONS]\n\nOptions:\n  --force  Force sync\n'
  exit 0
fi
exit 2
"#
    }

    #[test]
    fn cli_from_app_auto_fallback_and_no_help_fallback_flag() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        let tmp = tempfile::tempdir().expect("tempdir for cli --from-app fallback");
        let help_cli = write_exec(tmp.path(), "helponly", help_only_script());

        let auto_out = Command::new(bin)
            .args([
                "--from-app",
                help_cli.to_str().expect("utf8 path"),
                "-t",
                "warp",
            ])
            .output()
            .expect("run --from-app with automatic fallback");
        assert!(
            auto_out.status.success(),
            "--from-app should succeed via automatic --help fallback: {}",
            String::from_utf8_lossy(&auto_out.stderr)
        );
        let stdout = String::from_utf8(auto_out.stdout).expect("utf8 warp stdout");
        let stderr = String::from_utf8_lossy(&auto_out.stderr);
        assert!(
            stdout.contains("const completionSpec: Fig.Spec")
                && stdout.contains("\"sync\"")
                && stdout.contains("\"--force\""),
            "stdout must contain pure synthesized Warp completion"
        );
        assert!(
            !stdout.contains("synthesized completions from --help"),
            "fallback notice must never pollute stdout"
        );
        assert!(
            stderr.contains("synthesized completions from --help"),
            "stderr should log concise fallback notice: {stderr}"
        );

        let strict_out = Command::new(bin)
            .args([
                "--from-app",
                help_cli.to_str().expect("utf8 path"),
                "--no-help-fallback",
                "-t",
                "warp",
            ])
            .output()
            .expect("run --from-app --no-help-fallback");
        assert!(
            !strict_out.status.success(),
            "--no-help-fallback must fail on help-only binary"
        );
        let strict_stderr = String::from_utf8_lossy(&strict_out.stderr);
        assert!(
            strict_stderr.contains("usage_ide_completions::app_discovery_failed"),
            "strict mode must report app_discovery_failed diagnostic: {strict_stderr}"
        );
    }

    #[test]
    fn cli_zero_flag_generate_completion_installs_ide_and_pipes_shell() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        let tmp = tempfile::tempdir().expect("tempdir for zero-flag generate completion");
        let fake_home = tmp.path().join("home");
        let help_cli = write_exec(tmp.path(), "helponly", help_only_script());

        let ide_out = Command::new(bin)
            .args([
                "generate",
                "completion",
                "warp",
                help_cli.to_str().expect("utf8 cli path"),
                "--install",
            ])
            .env("HOME", &fake_home)
            .output()
            .expect("run zero-flag generate completion warp --install");
        assert!(
            ide_out.status.success(),
            "zero-flag generate completion warp --install failed: {}",
            String::from_utf8_lossy(&ide_out.stderr)
        );
        let installed = fake_home
            .join(".fig")
            .join("autocomplete")
            .join("src")
            .join("helponly.ts");
        let installed_text =
            std::fs::read_to_string(&installed).expect("installed Warp completion must exist");
        assert!(
            installed_text.contains("name: \"helponly\"") && installed_text.contains("\"--force\""),
            "installed Warp completion must contain synthesized subcommands and flags"
        );

        let piped_kdl = tmp.path().join("shell_piped.kdl");
        let fake_usage = write_exec(
            tmp.path(),
            "fake-usage",
            &format!(
                "#!/bin/sh\ncat > '{}'\necho '# generated bash completion'\n",
                piped_kdl.display()
            ),
        );
        let shell_out = Command::new(bin)
            .args([
                "generate",
                "completion",
                "bash",
                help_cli.to_str().expect("utf8 cli path"),
                "--usage-bin",
                fake_usage.to_str().expect("utf8 fake usage path"),
            ])
            .output()
            .expect("run zero-flag generate completion bash");
        assert!(
            shell_out.status.success(),
            "zero-flag generate completion bash failed: {}",
            String::from_utf8_lossy(&shell_out.stderr)
        );
        let shell_stdout = String::from_utf8(shell_out.stdout).expect("utf8 shell stdout");
        let shell_stderr = String::from_utf8_lossy(&shell_out.stderr);
        assert_eq!(
            shell_stdout.trim(),
            "# generated bash completion",
            "stdout must stay pure shell completion output"
        );
        assert!(
            shell_stderr.contains("synthesized completions from --help"),
            "stderr must note automatic --help fallback: {shell_stderr}"
        );
        let kdl = std::fs::read_to_string(&piped_kdl).expect("piped KDL captured");
        assert!(
            kdl.contains("cmd sync") && kdl.contains("--force"),
            "synthesized KDL must be piped to usage for shell completion"
        );
    }

    #[test]
    fn cli_auto_install_handles_mixed_usage_and_help_only_binaries() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        let tmp = tempfile::tempdir().expect("tempdir for auto-install");
        let fake_home = tmp.path().join("home");

        let native_cli = write_exec(
            tmp.path(),
            "nativeapp",
            r#"#!/bin/sh
if [ "$1" = "__usage_spec__" ]; then
  printf 'name "nativeapp"\nbin "nativeapp"\ncmd "doctor" help="Check health"\n'
  exit 0
fi
exit 1
"#,
        );
        let help_cli = write_exec(tmp.path(), "helponly", help_only_script());

        let out = Command::new(bin)
            .args([
                "auto-install",
                "warp",
                native_cli.to_str().expect("utf8 native path"),
                help_cli.to_str().expect("utf8 help path"),
                "--force",
            ])
            .env("HOME", &fake_home)
            .output()
            .expect("run auto-install for two binaries");
        assert!(
            out.status.success(),
            "auto-install failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );

        let native_ts = std::fs::read_to_string(
            fake_home
                .join(".fig")
                .join("autocomplete")
                .join("src")
                .join("nativeapp.ts"),
        )
        .expect("nativeapp.ts installed");
        let help_ts = std::fs::read_to_string(
            fake_home
                .join(".fig")
                .join("autocomplete")
                .join("src")
                .join("helponly.ts"),
        )
        .expect("helponly.ts installed");
        assert!(
            native_ts.contains("\"doctor\""),
            "nativeapp completion must use native __usage_spec__ output"
        );
        assert!(
            help_ts.contains("\"sync\"") && help_ts.contains("\"--force\""),
            "helponly completion must use automatic --help fallback"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !stderr.contains("no Usage spec found for 'nativeapp'")
                && stderr.contains("no Usage spec found for 'helponly'"),
            "fallback note must fire only for helponly, not nativeapp: {stderr}"
        );
    }
}
