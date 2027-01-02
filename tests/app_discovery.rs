//! Integration tests for standard install paths, installed CLI app probing, `#USAGE` scripts,
//! and CLI `--from-app` / `--spec-args` / `--from-script` / `--install` workflows.

use std::path::{Path, PathBuf};

use usage_ide_completions::{IdeTarget, UsageIdeCompletionsError};

#[test]
fn install_path_in_maps_all_seven_targets_and_xdg_config() {
    let home = Path::new("/fake/home");
    let custom_xdg = Path::new("/custom/xdg");

    let default_cases = [
        (IdeTarget::Warp, "/fake/home/.fig/autocomplete/src/mise.ts"),
        (IdeTarget::Fig, "/fake/home/.fig/autocomplete/src/mise.ts"),
        (
            IdeTarget::WarpWorkflows,
            "/fake/home/.warp/workflows/mise.yaml",
        ),
        (
            IdeTarget::Inshellisense,
            "/fake/home/.inshellisense/specs/mise.ts",
        ),
        (
            IdeTarget::InshellisenseJson,
            "/fake/home/.inshellisense/specs/mise.json",
        ),
        (
            IdeTarget::Carapace,
            "/fake/home/.config/carapace/specs/mise.yaml",
        ),
        (
            IdeTarget::Nushell,
            "/fake/home/.config/nushell/completions/mise.nu",
        ),
    ];

    assert_eq!(
        default_cases.len(),
        IdeTarget::ALL.len(),
        "test table must cover every IdeTarget variant"
    );

    for (target, expected) in default_cases {
        let got = target
            .install_path_in("mise", home, None)
            .expect("valid binary name must resolve");
        assert_eq!(
            got,
            PathBuf::from(expected),
            "default install path mismatch for {target}"
        );
    }

    assert_eq!(
        IdeTarget::Carapace
            .install_path_in("mise", home, Some(custom_xdg))
            .expect("carapace XDG path"),
        PathBuf::from("/custom/xdg/carapace/specs/mise.yaml"),
        "Carapace must honor XDG_CONFIG_HOME"
    );
    assert_eq!(
        IdeTarget::Nushell
            .install_path_in("mise", home, Some(custom_xdg))
            .expect("nushell XDG path"),
        PathBuf::from("/custom/xdg/nushell/completions/mise.nu"),
        "Nushell must honor XDG_CONFIG_HOME"
    );
    assert_eq!(
        IdeTarget::Carapace
            .install_path_in("mise", home, Some(Path::new("")))
            .expect("empty XDG path falls back to home/.config"),
        PathBuf::from("/fake/home/.config/carapace/specs/mise.yaml"),
        "empty XDG_CONFIG_HOME should fall back to <home>/.config"
    );
}

#[test]
fn install_path_in_rejects_empty_and_path_traversal_binary_names() {
    let home = Path::new("/fake/home");
    let invalid_names = [
        "",
        "   ",
        ".",
        "..",
        "../bad",
        "foo/bar",
        "foo\\bar",
        "a..b",
        "bad\0name",
        " leading",
        "trailing ",
    ];

    for bad in invalid_names {
        for &target in IdeTarget::ALL {
            let err = target
                .install_path_in(bad, home, None)
                .expect_err("unsafe binary name must be rejected");
            assert!(
                matches!(err, UsageIdeCompletionsError::InvalidBinaryName(ref name) if name == bad),
                "target {target} must return InvalidBinaryName for {bad:?}, got {err}"
            );
        }
    }
}

#[cfg(feature = "kdl")]
mod kdl_discovery {
    use std::time::Duration;

    use usage_ide_completions::{
        AppDiscoveryOptions, DEFAULT_PROBE_COMMANDS, DEFAULT_PROBE_TIMEOUT, DiscoveredSpec,
        IdeTarget, UsageIdeCompletionsError, discover_app_spec, discover_script_spec,
        render_from_script_file,
    };

    #[test]
    fn app_discovery_options_builders_and_getters_round_trip() {
        let defaults = AppDiscoveryOptions::default();
        assert_eq!(
            defaults,
            AppDiscoveryOptions::new(),
            "Default and new() must agree"
        );
        assert_eq!(
            defaults.probe_commands().len(),
            DEFAULT_PROBE_COMMANDS.len(),
            "default options must include every standard probe"
        );
        assert_eq!(
            defaults.timeout(),
            DEFAULT_PROBE_TIMEOUT,
            "default timeout must match DEFAULT_PROBE_TIMEOUT"
        );
        assert_eq!(
            defaults.bin_name_override(),
            None,
            "bin_name_override should be None by default"
        );

        let custom = AppDiscoveryOptions::new()
            .with_spec_args(["spec", "dump"])
            .with_bin_name("custom-bin")
            .with_timeout(Duration::from_secs(3));
        assert_eq!(
            custom.probe_commands(),
            &[vec!["spec".to_owned(), "dump".to_owned()]],
            "with_spec_args must replace fallback probes with one probe"
        );
        assert_eq!(
            custom.bin_name_override(),
            Some("custom-bin"),
            "with_bin_name must populate bin_name_override"
        );
        assert_eq!(
            custom.timeout(),
            Duration::from_secs(3),
            "with_timeout must update timeout"
        );
    }

    #[test]
    fn discovers_and_renders_usage_scripts_with_and_without_shebang() {
        let tmp = tempfile::tempdir().expect("tempdir for usage scripts");

        let explicit_script = tmp.path().join("release.sh");
        let explicit_body = "\
#!/usr/bin/env bash
#USAGE bin \"release-bot\"
#USAGE about \"Cut a tagged release\"
#USAGE flag \"-d --dry-run\" help=\"Preview without tagging\"
#USAGE arg \"<channel>\" {
#USAGE   choices \"stable\" \"beta\"
#USAGE }
echo running
";
        std::fs::write(&explicit_script, explicit_body).expect("write shebang #USAGE script");

        let discovered = discover_script_spec(&explicit_script).expect("discover #USAGE script");
        assert_eq!(
            discovered.bin_name, "release-bot",
            "explicit #USAGE bin should win over filename"
        );
        assert!(
            discovered.probe_used.is_empty(),
            "script discovery should report empty probe_used"
        );

        let rendered = render_from_script_file(&explicit_script, IdeTarget::Warp)
            .expect("render #USAGE script to Warp");
        assert_eq!(
            rendered.bin_name, "release-bot",
            "rendered bin_name must match #USAGE bin"
        );
        assert_eq!(
            rendered.target,
            IdeTarget::Warp,
            "rendered target must match requested target"
        );
        assert!(
            rendered.content.contains("name: \"release-bot\"")
                && rendered.content.contains("--dry-run"),
            "rendered Warp spec must contain binary name and flag"
        );

        let inferred_script = tmp.path().join("deploy-task");
        let inferred_body = "\
#!/usr/bin/env bash
#USAGE cmd \"apply\" help=\"Apply deployment\"
echo ok
";
        std::fs::write(&inferred_script, inferred_body).expect("write inferred-bin script");
        let inferred = render_from_script_file(&inferred_script, IdeTarget::Carapace)
            .expect("render inferred-bin script");
        assert_eq!(
            inferred.bin_name, "deploy-task",
            "omitted #USAGE bin should default to script filename"
        );
        assert!(
            inferred.content.contains("name: \"deploy-task\""),
            "Carapace output should use inferred filename"
        );

        let no_shebang_script = tmp.path().join("noshebang.sh");
        let no_shebang_body = "\
#USAGE bin \"noshebang\"
#USAGE flag \"-v --verbose\" help=\"Verbose output\"
echo ok
";
        std::fs::write(&no_shebang_script, no_shebang_body).expect("write shebang-less script");
        let no_shebang = discover_script_spec(&no_shebang_script)
            .expect("shebang-less #USAGE script should parse");
        assert_eq!(
            no_shebang.bin_name, "noshebang",
            "shebang-less script must preserve #USAGE bin"
        );

        let plain_script = tmp.path().join("plain.sh");
        std::fs::write(&plain_script, "#!/bin/sh\necho hello\n").expect("write plain script");
        let err = discover_script_spec(&plain_script)
            .expect_err("plain script without #USAGE headers must fail");
        assert!(
            matches!(err, UsageIdeCompletionsError::ScriptSpecFailed { .. }),
            "plain script must return ScriptSpecFailed, got {err}"
        );
    }

    #[test]
    fn missing_binary_and_kdl_round_trip_behave_cleanly() {
        let missing = discover_app_spec("/nonexistent/usage-ide-completions-missing-bin")
            .expect_err("missing executable must fail discovery");
        assert!(
            matches!(
                missing,
                UsageIdeCompletionsError::AppDiscoveryFailed { ref attempts, .. }
                    if attempts.len() == 1
            ),
            "missing executable should stop after initial spawn failure, got {missing}"
        );

        let spec = DiscoveredSpec::from_kdl("name \"mini\"\nbin \"mini\"\ncmd \"ping\"\n")
            .expect("parse KDL into DiscoveredSpec");
        let rendered = spec
            .render(IdeTarget::Nushell)
            .expect("render DiscoveredSpec to Nushell");
        assert_eq!(rendered.bin_name, "mini", "KDL spec bin_name preserved");
        assert!(
            rendered.content.contains("export extern \"mini ping\""),
            "Nushell render must include subcommand"
        );
    }
}

#[cfg(all(feature = "kdl", unix))]
mod unix_app_probes {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use usage_ide_completions::{
        AppDiscoveryOptions, DEFAULT_PROBE_COMMANDS, IdeTarget, UsageIdeCompletionsError,
        discover_app_spec, discover_app_spec_with, render_from_app, render_from_app_with,
    };

    fn write_fake_cli(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write fake CLI script");
        let mut perms = std::fs::metadata(&path)
            .expect("stat fake CLI script")
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod +x fake CLI script");
        path
    }

    #[test]
    fn probes_canonical_usage_spec_subcommand_first() {
        assert_eq!(
            DEFAULT_PROBE_COMMANDS.first(),
            Some(&&["__usage_spec__"][..]),
            "DEFAULT_PROBE_COMMANDS must probe usage-rs 8's `__usage_spec__` first"
        );

        let tmp = tempfile::tempdir().expect("tempdir for __usage_spec__ probe");
        let log_path = tmp.path().join("invocations.log");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"__usage_spec__\" ]; then\n  printf 'name \"v8-app\"\\nbin \"v8-app\"\\ncmd \"verify\" help=\"Verify state\"\\n'\n  exit 0\nfi\nexit 2\n",
            log_path.display()
        );
        let cli = write_fake_cli(tmp.path(), "v8-app", &script);

        let discovered = discover_app_spec(&cli).expect("__usage_spec__ probe should succeed");
        assert_eq!(
            discovered.probe_used,
            vec!["__usage_spec__".to_owned()],
            "should succeed on the canonical `__usage_spec__` probe"
        );
        assert_eq!(
            discovered.bin_name, "v8-app",
            "bin_name from __usage_spec__"
        );
        let calls = std::fs::read_to_string(&log_path).expect("invocation log must exist");
        let lines: Vec<&str> = calls.lines().collect();
        assert_eq!(
            lines,
            vec!["__usage_spec__"],
            "binary must only be probed once when `__usage_spec__` succeeds first"
        );
    }

    #[test]
    fn probes_fallback_to_usage_spec_and_completions_usage() {
        let tmp = tempfile::tempdir().expect("tempdir for fallback probes");

        let usage_spec_cli = write_fake_cli(
            tmp.path(),
            "flag-app",
            r#"#!/bin/sh
if [ "$1" = "--usage-spec" ]; then
  printf 'name "flag-app"\nbin "flag-app"\ncmd "check" help="Run checks"\n'
  exit 0
fi
echo "unknown command: $*" >&2
exit 2
"#,
        );
        let first = render_from_app(&usage_spec_cli, IdeTarget::Carapace)
            .expect("fallback probe to --usage-spec should succeed");
        assert_eq!(
            first.probe_used,
            vec!["--usage-spec".to_owned()],
            "should fall back from `usage` to `--usage-spec`"
        );
        assert_eq!(first.bin_name, "flag-app", "bin_name from spec");
        assert!(
            first.content.contains("name: \"flag-app\"")
                && first.content.contains("name: \"check\""),
            "Carapace output must contain app and check command"
        );

        let completions_cli = write_fake_cli(
            tmp.path(),
            "subcmd-app",
            r#"#!/bin/sh
if [ "$1" = "completions" ] && [ "$2" = "usage" ]; then
  printf 'name "subcmd-app"\nbin "subcmd-app"\ncmd "sync" help="Sync state"\n'
  exit 0
fi
echo "unsupported: $*" >&2
exit 1
"#,
        );
        let second = discover_app_spec(&completions_cli)
            .expect("fallback probe to `completions usage` should succeed");
        assert_eq!(
            second.probe_used,
            vec!["completions".to_owned(), "usage".to_owned()],
            "should fall back to `completions usage`"
        );
        assert_eq!(second.bin_name, "subcmd-app", "bin_name from subcmd-app");
    }

    #[test]
    fn rejects_exit_zero_help_text_and_fills_omitted_bin_from_basename() {
        let tmp = tempfile::tempdir().expect("tempdir for help-text rejection");
        let cli = write_fake_cli(
            tmp.path(),
            "basename-tool",
            r#"#!/bin/sh
if [ "$1" = "usage" ]; then
  printf 'Usage: basename-tool [OPTIONS] <COMMAND>\n\nCommands:\n  ping  Check health\n'
  exit 0
fi
if [ "$1" = "--usage-spec" ]; then
  printf 'cmd "ping" help="Check health"\n'
  exit 0
fi
exit 1
"#,
        );

        let rendered = render_from_app(&cli, IdeTarget::InshellisenseJson)
            .expect("must skip invalid help text and accept valid KDL from --usage-spec");
        assert_eq!(
            rendered.probe_used,
            vec!["--usage-spec".to_owned()],
            "exit-0 help text on `usage` must be rejected as non-KDL"
        );
        assert_eq!(
            rendered.bin_name, "basename-tool",
            "omitted `bin` in KDL should fall back to executable basename"
        );
        let json: serde_json::Value =
            serde_json::from_str(&rendered.content).expect("valid Inshellisense JSON");
        assert_eq!(
            json["name"], "basename-tool",
            "rendered JSON name must reflect executable basename"
        );

        let overridden = render_from_app_with(
            &cli,
            IdeTarget::Carapace,
            &AppDiscoveryOptions::new().with_bin_name("aliased"),
        )
        .expect("explicit bin_name override should render");
        assert_eq!(
            overridden.bin_name, "aliased",
            "with_bin_name must override inferred basename"
        );
        assert!(
            overridden.content.contains("name: \"aliased\""),
            "rendered Carapace YAML must use overridden binary name"
        );
    }

    #[test]
    fn supports_explicit_spec_args_reports_all_failed_probes_and_enforces_timeout() {
        let tmp = tempfile::tempdir().expect("tempdir for custom spec-args and errors");

        let custom_cli = write_fake_cli(
            tmp.path(),
            "custom-probe",
            r#"#!/bin/sh
if [ "$1" = "spec" ] && [ "$2" = "dump" ]; then
  printf 'name "custom-probe"\nbin "custom-probe"\ncmd "run"\n'
  exit 0
fi
echo "nope: $*" >&2
exit 3
"#,
        );
        let all_failed = discover_app_spec(&custom_cli)
            .expect_err("default probes must fail against custom-only CLI");
        let display = all_failed.to_string();
        match &all_failed {
            UsageIdeCompletionsError::AppDiscoveryFailed { attempts, .. } => {
                assert_eq!(
                    attempts.len(),
                    DEFAULT_PROBE_COMMANDS.len(),
                    "all default probes should be attempted and reported"
                );
                assert!(
                    attempts
                        .iter()
                        .all(|a| a.reason.contains("exited with status 3")),
                    "every failed attempt should record exit status 3"
                );
            }
            other => panic_free_mismatch("AppDiscoveryFailed", other),
        }
        for probe in DEFAULT_PROBE_COMMANDS {
            let joined = probe.join(" ");
            assert!(
                display.contains(&joined),
                "error display `{display}` must list tried probe `{joined}`"
            );
        }

        let explicit = discover_app_spec_with(
            &custom_cli,
            &AppDiscoveryOptions::new().with_spec_args(["spec", "dump"]),
        )
        .expect("explicit spec_args must succeed");
        assert_eq!(
            explicit.probe_used,
            vec!["spec".to_owned(), "dump".to_owned()],
            "probe_used must record explicit spec_args"
        );

        let hanging_cli = write_fake_cli(tmp.path(), "hang-cli", "#!/bin/sh\nsleep 30\n");
        let timed_out = discover_app_spec_with(
            &hanging_cli,
            &AppDiscoveryOptions::new()
                .with_spec_args(["usage"])
                .with_timeout(Duration::from_millis(150)),
        )
        .expect_err("hanging CLI must time out cleanly");
        assert!(
            timed_out.to_string().contains("timed out"),
            "timeout error `{timed_out}` must mention timeout"
        );
    }

    fn panic_free_mismatch(expected: &str, got: &UsageIdeCompletionsError) {
        assert_eq!(
            got.to_string(),
            expected,
            "unexpected error variant: expected {expected}, got {got}"
        );
    }
}

#[cfg(feature = "cli")]
mod cli_discovery_errors {
    use std::process::Command;

    #[test]
    fn cli_rejects_conflicting_discovery_and_install_flags() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        for (args, expected) in [
            (
                &["--from-app", "mise", "--install", "-o", "out.ts"][..],
                "--install cannot be combined with -o/--out",
            ),
            (
                &["--from-app", "mise", "--from-script", "run.sh"][..],
                "conflicting input sources",
            ),
            (
                &["--spec-args", "usage"][..],
                "--spec-args can only be used together with --from-app",
            ),
        ] {
            let out = Command::new(bin)
                .args(args)
                .output()
                .expect("run CLI conflict check");
            assert!(!out.status.success(), "args {args:?} must exit non-zero");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.contains(expected),
                "stderr `{stderr}` for {args:?} missing `{expected}`"
            );
        }
    }
}

#[cfg(all(feature = "cli", unix))]
mod unix_cli_workflows {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn write_executable(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write executable script");
        let mut perms = std::fs::metadata(&path)
            .expect("stat executable script")
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod +x script");
        path
    }

    #[test]
    fn cli_from_app_spec_args_and_install_write_to_standard_paths() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        let tmp = tempfile::tempdir().expect("tempdir for CLI --from-app and --install");
        let fake_home = tmp.path().join("home");
        let fake_xdg = tmp.path().join("xdg");

        let fake_app = write_executable(
            tmp.path(),
            "demo-app",
            r#"#!/bin/sh
if [ "$1" = "completions" ] && [ "$2" = "usage" ]; then
  printf 'name "demo-app"\nbin "demo-app"\ncmd "doctor" help="Check health"\n'
  exit 0
fi
if [ "$1" = "spec" ] && [ "$2" = "kdl" ]; then
  printf 'name "demo-app"\nbin "demo-app"\ncmd "custom" help="Custom command"\n'
  exit 0
fi
exit 2
"#,
        );

        let custom_out = Command::new(bin)
            .args([
                "-a",
                fake_app.to_str().expect("utf8 fake app path"),
                "--spec-args=spec kdl",
                "--target=inshellisense-json",
            ])
            .output()
            .expect("run CLI with --from-app and --spec-args");
        assert!(
            custom_out.status.success(),
            "CLI --from-app --spec-args must succeed: {}",
            String::from_utf8_lossy(&custom_out.stderr)
        );
        let parsed: serde_json::Value =
            serde_json::from_slice(&custom_out.stdout).expect("valid JSON output");
        assert_eq!(
            parsed["subcommands"][0]["name"], "custom",
            "explicit --spec-args must render custom subcommand"
        );

        for (target, use_xdg, expected_rel) in [
            ("warp", true, "home/.fig/autocomplete/src/demo-app.ts"),
            ("warp-workflows", true, "home/.warp/workflows/demo-app.yaml"),
            (
                "inshellisense",
                true,
                "home/.inshellisense/specs/demo-app.ts",
            ),
            ("carapace", true, "xdg/carapace/specs/demo-app.yaml"),
            (
                "nushell",
                false,
                "home/.config/nushell/completions/demo-app.nu",
            ),
        ] {
            let mut cmd = Command::new(bin);
            cmd.arg("--from-app")
                .arg(&fake_app)
                .args(["--target", target, "--install"])
                .env("HOME", &fake_home)
                .env_remove("XDG_CONFIG_HOME");
            if use_xdg {
                cmd.env("XDG_CONFIG_HOME", &fake_xdg);
            }
            let out = cmd.output().expect("run CLI --install");
            assert!(
                out.status.success(),
                "--install for {target} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let installed_path = tmp.path().join(expected_rel);
            assert!(
                installed_path.is_file(),
                "expected installed file at {}",
                installed_path.display()
            );
            let content = std::fs::read_to_string(&installed_path).expect("read installed file");
            assert!(
                content.contains("demo-app") && content.contains("doctor"),
                "installed {target} file must contain rendered app completion"
            );
        }
    }

    #[test]
    fn cli_from_script_installs_completion_and_reports_failing_app_probes() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        let tmp = tempfile::tempdir().expect("tempdir for CLI --from-script");
        let fake_home = tmp.path().join("home");

        let script = tmp.path().join("backup.sh");
        std::fs::write(
            &script,
            "#!/usr/bin/env bash\n#USAGE bin \"backup-cli\"\n#USAGE cmd \"now\" help=\"Run backup\"\necho hi\n",
        )
        .expect("write #USAGE script");

        let out = Command::new(bin)
            .arg("--from-script")
            .arg(&script)
            .args(["--target", "inshellisense-json", "--install"])
            .env("HOME", &fake_home)
            .output()
            .expect("run CLI --from-script --install");
        assert!(
            out.status.success(),
            "--from-script --install failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let installed = fake_home
            .join(".inshellisense")
            .join("specs")
            .join("backup-cli.json");
        let content = std::fs::read_to_string(&installed).expect("read installed script JSON");
        let json: serde_json::Value = serde_json::from_str(&content).expect("valid JSON");
        assert_eq!(json["name"], "backup-cli", "installed script bin name");
        assert_eq!(
            json["subcommands"][0]["name"], "now",
            "installed script subcommand"
        );

        let broken = write_executable(
            tmp.path(),
            "broken-cli",
            "#!/bin/sh\necho bad >&2\nexit 9\n",
        );
        let fail = Command::new(bin)
            .arg("--from-app")
            .arg(&broken)
            .output()
            .expect("run failing --from-app");
        assert!(!fail.status.success(), "failing binary must exit non-zero");
        let stderr = String::from_utf8_lossy(&fail.stderr);
        assert!(
            stderr.contains("`usage`")
                && stderr.contains("`--usage-spec`")
                && stderr.contains("`completions usage`")
                && stderr.contains("exited with status 9"),
            "stderr `{stderr}` must report tried probes and exit status"
        );
    }
}
