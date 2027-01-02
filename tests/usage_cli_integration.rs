//! Integration tests for `usage generate completion` compatibility, foreign-file `--force`
//! protection, `<BIN>` overrides, `--usage-cmd` execution, and `usage` CLI shell delegation.

use usage_ide_completions::{
    CompletionTarget, GENERATED_FILE_MARKER, IdeTarget, InstallStatus, OverwritePolicy,
    UsageIdeCompletionsError, UsageShell, install_completion_in,
};

#[test]
fn completion_target_and_usage_shell_parse_and_convert() {
    for (raw, expected) in [
        ("bash", CompletionTarget::UsageShell(UsageShell::Bash)),
        ("zsh", CompletionTarget::UsageShell(UsageShell::Zsh)),
        ("fish", CompletionTarget::UsageShell(UsageShell::Fish)),
        (
            "powershell",
            CompletionTarget::UsageShell(UsageShell::PowerShell),
        ),
        ("pwsh", CompletionTarget::UsageShell(UsageShell::PowerShell)),
        ("elvish", CompletionTarget::UsageShell(UsageShell::Elvish)),
        ("warp", CompletionTarget::Ide(IdeTarget::Warp)),
        (
            "warp-workflows",
            CompletionTarget::Ide(IdeTarget::WarpWorkflows),
        ),
        ("carapace", CompletionTarget::Ide(IdeTarget::Carapace)),
        ("nushell", CompletionTarget::Ide(IdeTarget::Nushell)),
        ("nu", CompletionTarget::Ide(IdeTarget::Nushell)),
    ] {
        assert_eq!(
            CompletionTarget::parse(raw).expect("valid completion target"),
            expected,
            "CompletionTarget::parse({raw:?})"
        );
    }

    assert_eq!(
        CompletionTarget::Ide(IdeTarget::Nushell)
            .into_usage_shell()
            .expect("nushell maps to UsageShell::Nu"),
        UsageShell::Nu,
        "nushell must convert to UsageShell::Nu for --via-usage"
    );
    assert!(
        matches!(
            CompletionTarget::Ide(IdeTarget::Warp).into_usage_shell(),
            Err(UsageIdeCompletionsError::UnsupportedViaUsageTarget(ref target)) if target == "warp"
        ),
        "non-shell IDE target must reject into_usage_shell"
    );
    assert!(
        matches!(
            CompletionTarget::parse("tcsh"),
            Err(UsageIdeCompletionsError::UnknownCompletionTarget(ref bad)) if bad == "tcsh"
        ),
        "unknown target must return UnknownCompletionTarget"
    );
}

#[test]
fn install_completion_in_protects_foreign_files_and_allows_owned_or_forced_updates() {
    let tmp = tempfile::tempdir().expect("tempdir for install_completion_in");
    let home = tmp.path().join("home");
    let xdg = tmp.path().join("xdg");

    let initial = format!("// {GENERATED_FILE_MARKER} (Warp).\nconst spec = 1;\n");
    let updated = format!("// {GENERATED_FILE_MARKER} (Warp).\nconst spec = 2;\n");

    let created = install_completion_in(
        IdeTarget::Warp,
        "mycli",
        &initial,
        &home,
        Some(&xdg),
        OverwritePolicy::PreserveForeign,
    )
    .expect("initial install should create file");
    assert_eq!(
        created.status,
        InstallStatus::Created,
        "first write is Created"
    );

    let unchanged = install_completion_in(
        IdeTarget::Warp,
        "mycli",
        &initial,
        &home,
        Some(&xdg),
        OverwritePolicy::PreserveForeign,
    )
    .expect("identical reinstall should be Unchanged");
    assert_eq!(
        unchanged.status,
        InstallStatus::Unchanged,
        "identical bytes are Unchanged"
    );

    let rewrote_owned = install_completion_in(
        IdeTarget::Warp,
        "mycli",
        &updated,
        &home,
        Some(&xdg),
        OverwritePolicy::PreserveForeign,
    )
    .expect("owned file update should succeed without Force");
    assert_eq!(
        rewrote_owned.status,
        InstallStatus::Updated,
        "owned file updates cleanly"
    );
    assert_eq!(
        std::fs::read_to_string(&rewrote_owned.path).expect("read updated file"),
        updated,
        "updated file contents match"
    );

    let foreign_path = IdeTarget::Carapace
        .install_path_in("mycli", &home, Some(&xdg))
        .expect("carapace path");
    std::fs::create_dir_all(foreign_path.parent().expect("parent dir"))
        .expect("create carapace parent dir");
    std::fs::write(&foreign_path, "# hand-written carapace spec\nname: mycli\n")
        .expect("write foreign file");

    let refused = install_completion_in(
        IdeTarget::Carapace,
        "mycli",
        &format!("# {GENERATED_FILE_MARKER}.\nname: \"mycli\"\n"),
        &home,
        Some(&xdg),
        OverwritePolicy::PreserveForeign,
    )
    .expect_err("foreign file must be preserved without Force");
    assert!(
        matches!(refused, UsageIdeCompletionsError::ExistingForeignFile { ref path } if path == &foreign_path),
        "expected ExistingForeignFile for foreign carapace spec, got {refused}"
    );
    assert!(
        std::fs::read_to_string(&foreign_path)
            .expect("read preserved foreign file")
            .contains("hand-written"),
        "foreign file must remain untouched after refusal"
    );

    let forced = install_completion_in(
        IdeTarget::Carapace,
        "mycli",
        &format!("# {GENERATED_FILE_MARKER}.\nname: \"mycli\"\n"),
        &home,
        Some(&xdg),
        OverwritePolicy::Force,
    )
    .expect("Force policy must replace foreign file");
    assert_eq!(
        forced.status,
        InstallStatus::Updated,
        "forced replacement reports Updated"
    );
    assert!(
        std::fs::read_to_string(&foreign_path)
            .expect("read overwritten file")
            .contains(GENERATED_FILE_MARKER),
        "forced write replaced foreign file contents"
    );
}

#[cfg(feature = "kdl")]
mod kdl_usage_cli {
    use usage_ide_completions::{
        IdeTarget, UsageCommandSpec, UsageIdeCompletionsError, render_from_kdl_for_bin,
    };

    #[test]
    fn usage_command_spec_handles_quotes_escapes_and_rejects_errors() {
        let simple = UsageCommandSpec::parse("mycli --usage-spec").expect("parse simple cmd");
        assert_eq!(simple.program(), "mycli", "simple program");
        assert_eq!(simple.args(), &["--usage-spec"], "simple args");

        let quoted = UsageCommandSpec::parse(r#"'/opt/my tools/cli' "sub cmd" --flag="a \"b\"""#)
            .expect("parse quoted cmd");
        assert_eq!(quoted.program(), "/opt/my tools/cli", "single-quoted path");
        assert_eq!(
            quoted.args(),
            &["sub cmd", "--flag=a \"b\""],
            "double-quoted args with escapes"
        );

        let escaped = UsageCommandSpec::parse(r"my\ cli spec").expect("parse backslash escape");
        assert_eq!(escaped.program(), "my cli", "backslash-escaped space");
        assert_eq!(escaped.args(), &["spec"], "escaped arg");

        for bad in ["", "   ", "mycli 'unclosed", "mycli \"unclosed", "mycli \\"] {
            assert!(
                matches!(
                    UsageCommandSpec::parse(bad),
                    Err(UsageIdeCompletionsError::InvalidUsageCommand(_))
                ),
                "malformed command {bad:?} must fail"
            );
        }
    }

    #[test]
    fn render_from_kdl_for_bin_overrides_omitted_and_existing_bin_names() {
        let no_bin_kdl = "cmd \"status\" help=\"Show status\"\n";
        let renamed_kdl = "name \"old\"\nbin \"old\"\ncmd \"status\" help=\"Show status\"\n";

        for &target in IdeTarget::ALL {
            let from_missing = render_from_kdl_for_bin(no_bin_kdl, Some("mycli"), target)
                .expect("render omitted-bin KDL with override");
            assert!(
                from_missing.contains("mycli"),
                "target {target} must emit overridden bin name when KDL omits bin"
            );

            let from_renamed = render_from_kdl_for_bin(renamed_kdl, Some("newcli"), target)
                .expect("render existing-bin KDL with override");
            assert!(
                from_renamed.contains("newcli") && !from_renamed.contains("\"old\""),
                "target {target} must replace old bin name with newcli"
            );
        }

        let preserved = render_from_kdl_for_bin(renamed_kdl, None, IdeTarget::Carapace)
            .expect("render without override preserves bin");
        assert!(
            preserved.contains("name: \"old\""),
            "None bin override should keep original bin"
        );
    }
}

#[cfg(all(feature = "kdl", unix))]
mod unix_library_delegation {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};

    use usage_ide_completions::{
        CompletionSpecSource, CompletionTarget, GenerateCompletionRequest, IdeTarget,
        OverwritePolicy, UsageCliDelegationOptions, UsageCliDelivery, UsageIdeCompletionsError,
        UsageShell, delegate_usage_cli_completion, generate_completion, render_from_usage_cmd,
    };

    fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write helper script");
        let mut perms = std::fs::metadata(&path).expect("stat script").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod +x script");
        path
    }

    #[test]
    fn render_from_usage_cmd_and_generate_completion_support_quoted_paths_and_overrides() {
        let tmp = tempfile::tempdir().expect("tempdir for quoted usage-cmd");
        let spaced_dir = tmp.path().join("dir with space");
        std::fs::create_dir_all(&spaced_dir).expect("create spaced dir");

        let fake_cli = write_script(
            &spaced_dir,
            "fake-cli",
            "#!/bin/sh\nif [ \"$1\" = \"--usage-spec\" ]; then\n  printf 'cmd \"sync\" help=\"Sync files\"\\n'\n  exit 0\nfi\nexit 2\n",
        );

        let usage_cmd = format!("'{}' --usage-spec", fake_cli.display());
        let rendered = render_from_usage_cmd(&usage_cmd, Some("mycli"), IdeTarget::Warp)
            .expect("render_from_usage_cmd with quoted path should succeed");
        assert_eq!(rendered.bin_name, "mycli", "explicit bin override applied");
        assert!(
            rendered.content.contains("name: \"mycli\"") && rendered.content.contains("\"sync\""),
            "Warp output includes overridden bin and subcommand"
        );

        let req = GenerateCompletionRequest::new(
            CompletionTarget::Ide(IdeTarget::Carapace),
            "mycli",
            CompletionSpecSource::UsageCmd {
                command: usage_cmd,
                cache_key: Some("1.0.0".to_owned()),
            },
        );
        let generated = generate_completion(&req).expect("generate_completion for IDE target");
        assert_eq!(generated.bin_name, "mycli", "generated bin_name matches");
        assert!(
            generated.content.contains("name: \"mycli\"") && generated.content.contains("\"sync\""),
            "Carapace output includes mycli and sync"
        );
    }

    #[test]
    fn delegate_usage_cli_completion_forwards_exact_args_stdin_and_reports_missing_bin() {
        let missing = delegate_usage_cli_completion(
            &UsageCliDelegationOptions::new(
                UsageShell::Bash,
                "mycli",
                CompletionSpecSource::InlineKdl("bin \"mycli\"\n".to_owned()),
            )
            .with_usage_bin("/nonexistent/fake-usage-bin"),
        )
        .expect_err("missing usage binary must fail");
        assert!(
            matches!(
                missing,
                UsageIdeCompletionsError::UsageCliDelegationFailed { .. }
            ) && missing.to_string().contains("JDX_USAGE_BIN"),
            "missing binary error should guide user to --usage-bin / JDX_USAGE_BIN, got {missing}"
        );

        let tmp = tempfile::tempdir().expect("tempdir for fake usage");
        let fake_usage = write_script(
            tmp.path(),
            "fake-usage",
            "#!/bin/sh\nfor a in \"$@\"; do printf 'ARG:%s\\n' \"$a\"; done\nif [ \"$6\" = \"-\" ]; then printf 'STDIN:'; cat; fi\n",
        );

        let opts = UsageCliDelegationOptions::new(
            UsageShell::Zsh,
            "mycli",
            CompletionSpecSource::UsageCmd {
                command: "mycli --usage-spec".to_owned(),
                cache_key: Some("2.0.0".to_owned()),
            },
        )
        .with_usage_bin(fake_usage.to_string_lossy().into_owned())
        .with_delivery(UsageCliDelivery::Install(OverwritePolicy::Force));

        let out = delegate_usage_cli_completion(&opts).expect("delegate to fake usage");
        let lines: Vec<&str> = out.content.lines().collect();
        assert_eq!(
            lines,
            vec![
                "ARG:generate",
                "ARG:completion",
                "ARG:zsh",
                "ARG:mycli",
                "ARG:--usage-cmd",
                "ARG:mycli --usage-spec",
                "ARG:--cache-key",
                "ARG:2.0.0",
                "ARG:--install",
                "ARG:--force",
            ],
            "delegated args must match usage generate completion order exactly"
        );

        let stdin_opts = UsageCliDelegationOptions::new(
            UsageShell::Fish,
            "mycli",
            CompletionSpecSource::InlineKdl("bin \"mycli\"\n".to_owned()),
        )
        .with_usage_bin(fake_usage.to_string_lossy().into_owned());
        let stdin_out = delegate_usage_cli_completion(&stdin_opts).expect("delegate stdin KDL");
        assert!(
            stdin_out
                .content
                .contains("ARG:--file\nARG:-\nSTDIN:bin \"mycli\""),
            "inline KDL delegation must pass `--file -` and stream stdin, got: {}",
            stdin_out.content
        );
    }
}

#[cfg(all(feature = "cli", unix))]
mod unix_cli_generate_completion {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn write_exec(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write executable");
        let mut perms = std::fs::metadata(&path)
            .expect("stat executable")
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod +x");
        path
    }

    #[test]
    fn cli_generate_completion_installs_ide_targets_with_bin_override_and_alias() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        let tmp = tempfile::tempdir().expect("tempdir for CLI generate completion");
        let fake_home = tmp.path().join("home");

        let spec_file = tmp.path().join("spec.usage.kdl");
        std::fs::write(
            &spec_file,
            "bin \"wrong-name\"\ncmd \"deploy\" help=\"Deploy service\"\n",
        )
        .expect("write spec file");

        let out = Command::new(bin)
            .args(["generate", "completion", "warp", "mycli", "--file"])
            .arg(&spec_file)
            .arg("--install")
            .env("HOME", &fake_home)
            .output()
            .expect("run generate completion warp");
        assert!(
            out.status.success(),
            "generate completion warp failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stdout.is_empty(), "--install must keep stdout empty");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("installing to"),
            "--install must report install path on stderr"
        );
        let warp_path = fake_home
            .join(".fig")
            .join("autocomplete")
            .join("src")
            .join("mycli.ts");
        let warp_text = std::fs::read_to_string(&warp_path).expect("read installed warp spec");
        assert!(
            warp_text.contains("name: \"mycli\"") && !warp_text.contains("wrong-name"),
            "<BIN> argument must override KDL bin in installed Warp spec"
        );

        let alias_out = Command::new(bin)
            .args(["generate", "c", "warp-workflows", "mycli", "-f"])
            .arg(&spec_file)
            .arg("--install")
            .env("HOME", &fake_home)
            .output()
            .expect("run generate c warp-workflows");
        assert!(
            alias_out.status.success(),
            "generate c alias failed: {}",
            String::from_utf8_lossy(&alias_out.stderr)
        );
        let wf_path = fake_home.join(".warp").join("workflows").join("mycli.yaml");
        let wf_text = std::fs::read_to_string(&wf_path).expect("read installed warp workflows");
        assert!(
            wf_text.contains("Auto-generated by usage-ide-completions")
                && wf_text.contains("mycli deploy"),
            "installed Warp Workflows must carry ownership marker and overridden bin"
        );
    }

    fn run_carapace_usage_cmd(
        home: &Path,
        xdg: &Path,
        usage_cmd: &str,
        extra: &[&str],
    ) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_usage-ide-completions"))
            .args([
                "generate",
                "completion",
                "carapace",
                "mycli",
                "--usage-cmd",
                usage_cmd,
                "--install",
            ])
            .args(extra)
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", xdg)
            .output()
            .expect("run generate completion carapace --usage-cmd")
    }

    fn read_lines(path: &Path) -> Vec<String> {
        std::fs::read_to_string(path)
            .expect("read recorded lines")
            .lines()
            .map(ToOwned::to_owned)
            .collect()
    }

    #[test]
    fn cli_usage_cmd_and_foreign_file_force_guard_work_end_to_end() {
        let tmp = tempfile::tempdir().expect("tempdir for --usage-cmd and --force");
        let fake_home = tmp.path().join("home");
        let fake_xdg = tmp.path().join("xdg");
        let fake_cli = write_exec(
            tmp.path(),
            "tool-cli",
            "#!/bin/sh\nif [ \"$1\" = \"--usage-spec\" ]; then\n  printf 'cmd \"lint\" help=\"Run linter\"\\n'\n  exit 0\nfi\nexit 1\n",
        );
        let usage_cmd = format!("{} --usage-spec", fake_cli.display());
        let carapace_path = fake_xdg.join("carapace").join("specs").join("mycli.yaml");

        let install = run_carapace_usage_cmd(&fake_home, &fake_xdg, &usage_cmd, &[]);
        assert!(
            install.status.success(),
            "carapace --usage-cmd --install failed: {}",
            String::from_utf8_lossy(&install.stderr)
        );
        assert!(
            std::fs::read_to_string(&carapace_path)
                .expect("read installed carapace spec")
                .contains("name: \"mycli\""),
            "installed carapace spec must contain mycli"
        );

        let reinstall = run_carapace_usage_cmd(&fake_home, &fake_xdg, &usage_cmd, &[]);
        assert!(
            reinstall.status.success(),
            "reinstalling owned generated file must succeed without --force"
        );

        std::fs::write(&carapace_path, "# custom user file\nname: mycli\n")
            .expect("write foreign carapace file");
        let blocked = run_carapace_usage_cmd(&fake_home, &fake_xdg, &usage_cmd, &[]);
        assert!(
            !blocked.status.success(),
            "installing over foreign file without --force must exit non-zero"
        );
        assert!(
            String::from_utf8_lossy(&blocked.stderr).contains("refusing to overwrite"),
            "blocked install must explain foreign-file refusal"
        );

        let forced = run_carapace_usage_cmd(&fake_home, &fake_xdg, &usage_cmd, &["--force"]);
        assert!(
            forced.status.success(),
            "--force must overwrite foreign file: {}",
            String::from_utf8_lossy(&forced.stderr)
        );
        assert!(
            std::fs::read_to_string(&carapace_path)
                .expect("read forced carapace spec")
                .contains("Auto-generated by usage-ide-completions"),
            "forced install must write generated completion"
        );
    }

    #[test]
    fn cli_delegates_bash_and_zsh_with_exact_forwarded_args() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        let tmp = tempfile::tempdir().expect("tempdir for shell delegation");
        let spec_file = tmp.path().join("mycli.usage.kdl");
        std::fs::write(&spec_file, "bin \"mycli\"\ncmd \"ping\" help=\"Ping\"\n")
            .expect("write spec file");
        let args_log = tmp.path().join("forwarded_args.txt");
        let fake_usage = write_exec(
            tmp.path(),
            "fake-usage",
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nprintf '# delegated completion\\n'\n",
                args_log.display()
            ),
        );

        let bash_out = Command::new(bin)
            .args(["generate", "completion", "bash", "mycli", "--file"])
            .arg(&spec_file)
            .arg("--usage-bin")
            .arg(&fake_usage)
            .args(["--install", "--force"])
            .output()
            .expect("run delegated bash --install --force");
        assert!(
            bash_out.status.success(),
            "delegated bash failed: {}",
            String::from_utf8_lossy(&bash_out.stderr)
        );
        assert_eq!(
            read_lines(&args_log),
            vec![
                "generate",
                "completion",
                "bash",
                "mycli",
                "--file",
                spec_file.to_str().expect("utf8 spec path"),
                "--install",
                "--force",
            ],
            "bash delegation must forward exact args including --install and --force"
        );

        let zsh_out = Command::new(bin)
            .args([
                "generate",
                "c",
                "zsh",
                "mycli",
                "--usage-cmd",
                "mycli --usage-spec",
                "--cache-key",
                "1.2.3",
                "--usage-bin",
            ])
            .arg(&fake_usage)
            .output()
            .expect("run delegated zsh with --usage-cmd and --cache-key");
        assert!(zsh_out.status.success(), "delegated zsh must succeed");
        assert_eq!(
            read_lines(&args_log),
            vec![
                "generate",
                "completion",
                "zsh",
                "mycli",
                "--usage-cmd",
                "mycli --usage-spec",
                "--cache-key",
                "1.2.3",
            ],
            "zsh delegation must forward --usage-cmd and --cache-key"
        );
    }

    #[test]
    fn cli_keeps_native_nushell_unless_via_usage_is_passed() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        let tmp = tempfile::tempdir().expect("tempdir for nushell delegation");
        let spec_file = tmp.path().join("mycli.usage.kdl");
        std::fs::write(&spec_file, "bin \"mycli\"\ncmd \"ping\" help=\"Ping\"\n")
            .expect("write spec file");
        let args_log = tmp.path().join("forwarded_args.txt");
        let fake_usage = write_exec(
            tmp.path(),
            "fake-usage",
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nprintf '# delegated nu\\n'\n",
                args_log.display()
            ),
        );

        let via_usage = Command::new(bin)
            .args([
                "generate",
                "completion",
                "nu",
                "mycli",
                "--via-usage",
                "--file",
            ])
            .arg(&spec_file)
            .arg("--usage-bin")
            .arg(&fake_usage)
            .output()
            .expect("run delegated nu --via-usage");
        assert!(via_usage.status.success(), "nu --via-usage must succeed");
        assert_eq!(
            read_lines(&args_log),
            vec![
                "generate",
                "completion",
                "nu",
                "mycli",
                "--file",
                spec_file.to_str().expect("utf8 spec path"),
            ],
            "nu --via-usage must delegate to usage generate completion nu"
        );

        let native_nu = Command::new(bin)
            .args(["generate", "completion", "nushell", "mycli", "--file"])
            .arg(&spec_file)
            .output()
            .expect("run native nushell without --via-usage");
        assert!(native_nu.status.success(), "native nushell must succeed");
        let native_stdout = String::from_utf8(native_nu.stdout).expect("utf8 native nushell");
        assert!(
            native_stdout.contains("export extern \"mycli ping\""),
            "native nushell target must render typed export extern definitions"
        );
    }
}
