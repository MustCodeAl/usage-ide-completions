//! Integration tests for transparent `usage` CLI pass-through, self-recursion protection,
//! and [`jdx_err::Diagnostic`] metadata & CLI error rendering.

mod diagnostic_metadata {
    use std::io;
    use std::path::PathBuf;

    use jdx_err::{Diagnostic, Severity};
    use usage_ide_completions::UsageIdeCompletionsError;

    #[test]
    fn core_error_variants_expose_codes_severity_and_help() {
        let cases: Vec<(UsageIdeCompletionsError, &str)> = vec![
            (
                UsageIdeCompletionsError::UnknownTarget("bogus".to_owned()),
                "usage_ide_completions::unknown_target",
            ),
            (
                UsageIdeCompletionsError::InvalidBinaryName("../bad".to_owned()),
                "usage_ide_completions::invalid_binary_name",
            ),
            (
                UsageIdeCompletionsError::UnknownCompletionTarget("tcsh".to_owned()),
                "usage_ide_completions::unknown_completion_target",
            ),
            (
                UsageIdeCompletionsError::UnsupportedViaUsageTarget("warp".to_owned()),
                "usage_ide_completions::unsupported_via_usage_target",
            ),
            (
                UsageIdeCompletionsError::UnsupportedTargetOperation {
                    target: "kdl".to_owned(),
                    operation: "--install",
                },
                "usage_ide_completions::unsupported_target_operation",
            ),
            (
                UsageIdeCompletionsError::MissingHomeDir,
                "usage_ide_completions::missing_home_dir",
            ),
            (
                UsageIdeCompletionsError::ExistingForeignFile {
                    path: PathBuf::from("/tmp/demo.ts"),
                },
                "usage_ide_completions::existing_foreign_file",
            ),
            (
                UsageIdeCompletionsError::InstallIo {
                    path: PathBuf::from("/tmp/demo.ts"),
                    source: io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
                },
                "usage_ide_completions::install_io",
            ),
        ];

        for (err, expected_code) in cases {
            assert_eq!(
                err.code().as_deref(),
                Some(expected_code),
                "Diagnostic::code mismatch for {err}"
            );
            assert_eq!(
                err.severity(),
                Severity::Error,
                "Diagnostic::severity must be Error for {err}"
            );
            assert!(
                err.help().is_some_and(|hint| !hint.trim().is_empty()),
                "Diagnostic::help must provide an actionable hint for {err}"
            );
        }
    }
}

#[cfg(feature = "kdl")]
mod kdl_diagnostics {
    use std::io;
    use std::path::PathBuf;

    use jdx_err::{Diagnostic, Severity};
    use usage_ide_completions::{
        IdeTarget, UsageIdeCompletionsError, discover_script_spec, render_from_kdl,
    };

    #[test]
    fn kdl_parse_errors_preserve_source_spans_and_help_through_diagnostic() {
        let broken_kdl = "name \"ok\"\nflag --output {\n  arg \"unterminated\n}\n";
        let err = render_from_kdl(broken_kdl, IdeTarget::Warp)
            .expect_err("broken KDL must return InvalidKdl");
        assert_eq!(
            err.code().as_deref(),
            Some("usage_ide_completions::invalid_kdl"),
            "InvalidKdl diagnostic code"
        );
        assert_eq!(err.severity(), Severity::Error, "InvalidKdl severity");
        assert!(
            err.help().is_some_and(|h| !h.is_empty()),
            "InvalidKdl must carry help text"
        );

        let labels = err.labels();
        assert!(
            !labels.is_empty(),
            "InvalidKdl must forward KDL source span labels from usage-lib"
        );
        let src = labels[0]
            .source
            .as_ref()
            .or_else(|| err.source_code())
            .expect("KDL parse label must carry source text");
        let loc = src.line_col(labels[0].span.offset);
        assert_eq!(loc.line, 3, "error span must point at line 3");

        let tmp = tempfile::tempdir().expect("tempdir for broken script spec");
        let broken_path = tmp.path().join("broken.usage.kdl");
        std::fs::write(&broken_path, broken_kdl).expect("write broken.usage.kdl");
        let file_err = discover_script_spec(&broken_path)
            .expect_err("broken file must return ScriptSpecFailed");
        assert_eq!(
            file_err.code().as_deref(),
            Some("usage_ide_completions::script_spec_failed"),
            "ScriptSpecFailed diagnostic code"
        );
        assert!(
            !file_err.labels().is_empty(),
            "ScriptSpecFailed must forward KDL source labels"
        );
    }

    #[test]
    fn kdl_feature_error_variants_have_codes_and_help() {
        let variants: Vec<(UsageIdeCompletionsError, &str)> = vec![
            (
                UsageIdeCompletionsError::InvalidUsageCommand("empty".to_owned()),
                "usage_ide_completions::invalid_usage_cmd",
            ),
            (
                UsageIdeCompletionsError::MissingSpecSource {
                    target: "bash".to_owned(),
                },
                "usage_ide_completions::missing_spec_source",
            ),
            (
                UsageIdeCompletionsError::AppDiscoveryFailed {
                    program: "demo".to_owned(),
                    attempts: Vec::new(),
                },
                "usage_ide_completions::app_discovery_failed",
            ),
            (
                UsageIdeCompletionsError::UsageCliDelegationFailed {
                    usage_bin: "usage".to_owned(),
                    shell: "bash".to_owned(),
                    reason: "failed".to_owned(),
                },
                "usage_ide_completions::usage_cli_delegation_failed",
            ),
            (
                UsageIdeCompletionsError::RecursiveUsageBinary {
                    path: PathBuf::from("/usr/local/bin/usage"),
                },
                "usage_ide_completions::recursive_usage_binary",
            ),
            (
                UsageIdeCompletionsError::UsageCliSpawnIo {
                    usage_bin: PathBuf::from("usage"),
                    command: "lint".to_owned(),
                    source: io::Error::new(io::ErrorKind::NotFound, "not found"),
                },
                "usage_ide_completions::usage_cli_spawn_io",
            ),
            (
                UsageIdeCompletionsError::UsageBinaryResolveIo {
                    path: PathBuf::from("/bad"),
                    source: io::Error::other("io"),
                },
                "usage_ide_completions::usage_binary_resolve_io",
            ),
            (
                UsageIdeCompletionsError::HelpDiscoveryFailed {
                    program: "demo".to_owned(),
                    reason: "no help".to_owned(),
                },
                "usage_ide_completions::help_discovery_failed",
            ),
            (
                UsageIdeCompletionsError::HelpFileIo {
                    path: PathBuf::from("missing.txt"),
                    source: io::Error::new(io::ErrorKind::NotFound, "missing"),
                },
                "usage_ide_completions::help_file_io",
            ),
        ];

        for (err, expected_code) in variants {
            assert_eq!(
                err.code().as_deref(),
                Some(expected_code),
                "Diagnostic::code mismatch for {err}"
            );
            assert!(
                err.help().is_some_and(|hint| !hint.trim().is_empty()),
                "Diagnostic::help must be non-empty for {err}"
            );
        }
    }
}

#[cfg(all(feature = "kdl", unix))]
mod passthrough_library {
    use std::error::Error as _;
    use std::io;
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;

    use usage_ide_completions::{
        UsageIdeCompletionsError, UsagePassthroughOptions, forward_usage_cli,
        resolve_real_usage_binary,
    };

    fn write_exec(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write executable");
        let mut perms = std::fs::metadata(&path).expect("stat file").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod +x");
        path
    }

    #[test]
    fn resolve_real_usage_binary_skips_self_symlink_and_blocks_recursion() {
        let tmp = tempfile::tempdir().expect("tempdir for recursion guard");
        let self_dir = tmp.path().join("self_bin");
        let wrapper_dir = tmp.path().join("path1");
        let real_dir = tmp.path().join("path2");
        std::fs::create_dir_all(&self_dir).expect("create self_bin");
        std::fs::create_dir_all(&wrapper_dir).expect("create path1");
        std::fs::create_dir_all(&real_dir).expect("create path2");

        let fake_self = write_exec(&self_dir, "usage-ide-completions", "#!/bin/sh\nexit 0\n");
        let self_link = wrapper_dir.join("usage");
        symlink(&fake_self, &self_link).expect("create usage -> self symlink");
        let real_usage = write_exec(&real_dir, "usage", "#!/bin/sh\nexit 0\n");

        let explicit_self = UsagePassthroughOptions::new()
            .with_usage_bin(self_link.to_str().expect("utf8 symlink path"))
            .with_self_exe(&fake_self);
        assert!(
            matches!(
                resolve_real_usage_binary(&explicit_self),
                Err(UsageIdeCompletionsError::RecursiveUsageBinary { .. })
            ),
            "explicit path pointing at current_exe must return RecursiveUsageBinary"
        );

        let layered = UsagePassthroughOptions::new()
            .with_usage_bin("usage")
            .with_self_exe(&fake_self)
            .with_search_paths([&wrapper_dir, &real_dir]);
        let resolved = resolve_real_usage_binary(&layered)
            .expect("should skip self symlink in path1 and pick real usage in path2");
        assert_eq!(
            resolved, real_usage,
            "must resolve to real usage binary in later PATH entry"
        );

        let only_self = UsagePassthroughOptions::new()
            .with_usage_bin("usage")
            .with_self_exe(&fake_self)
            .with_search_paths([&wrapper_dir]);
        assert!(
            matches!(
                resolve_real_usage_binary(&only_self),
                Err(UsageIdeCompletionsError::RecursiveUsageBinary { .. })
            ),
            "PATH containing only self symlink must return RecursiveUsageBinary"
        );
    }

    #[test]
    fn forward_usage_cli_preserves_exit_code_and_reports_missing_binary() {
        let tmp = tempfile::tempdir().expect("tempdir for forward_usage_cli");
        let args_file = tmp.path().join("args.txt");
        let fake_usage = write_exec(
            tmp.path(),
            "fake-usage",
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nif [ \"$1\" = \"fail\" ]; then exit 42; fi\nexit 0\n",
                args_file.display()
            ),
        );

        let opts = UsagePassthroughOptions::new()
            .with_usage_bin(fake_usage.to_str().expect("utf8 fake-usage path"));
        let ok_exit = forward_usage_cli(["lint", "demo.usage.kdl"], &opts)
            .expect("forward_usage_cli should succeed");
        assert_eq!(ok_exit.code(), 0, "zero exit code preserved");
        assert!(ok_exit.is_success(), "is_success true for exit 0");
        assert_eq!(
            std::fs::read_to_string(&args_file).expect("args captured"),
            "lint\ndemo.usage.kdl\n",
            "args forwarded verbatim"
        );

        let err_exit =
            forward_usage_cli(["fail", "--flag"], &opts).expect("non-zero child returns Ok(exit)");
        assert_eq!(err_exit.code(), 42, "non-zero exit code 42 preserved");
        assert!(!err_exit.is_success(), "is_success false for exit 42");
        assert_eq!(
            err_exit.to_exit_code(),
            ExitCode::from(42),
            "to_exit_code preserves 42"
        );

        let missing_opts = UsagePassthroughOptions::new().with_usage_bin(
            tmp.path()
                .join("missing-usage")
                .to_str()
                .expect("utf8 missing path"),
        );
        let spawn_err =
            forward_usage_cli(["lint"], &missing_opts).expect_err("missing binary must fail");
        assert!(
            matches!(spawn_err, UsageIdeCompletionsError::UsageCliSpawnIo { .. }),
            "missing usage binary must return UsageCliSpawnIo"
        );
        let io_err = spawn_err
            .source()
            .and_then(|s| s.downcast_ref::<io::Error>())
            .expect("UsageCliSpawnIo must expose io::Error source");
        assert_eq!(
            io_err.kind(),
            io::ErrorKind::NotFound,
            "spawn error source kind must be NotFound"
        );
    }
}

#[cfg(all(feature = "cli", unix))]
mod cli_passthrough_and_errors {
    use std::io::Write as _;
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    fn write_exec(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write fake executable");
        let mut perms = std::fs::metadata(&path).expect("stat file").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod +x");
        path
    }

    #[test]
    fn cli_forwards_standard_usage_commands_and_preserves_exit_code() {
        let tmp = tempfile::tempdir().expect("tempdir for cli passthrough");
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
        let fake_usage = write_exec(
            tmp.path(),
            "fake-usage",
            r#"#!/bin/sh
printf 'FORWARDED:%s\n' "$*"
if [ "$1" = "lint" ] && [ "$2" = "bad.kdl" ]; then
  exit 17
fi
exit 0
"#,
        );
        let usage_path = fake_usage.to_str().expect("utf8 fake-usage path");

        for args in [
            vec!["--usage-bin", usage_path, "lint", "spec.usage.kdl"],
            vec!["--usage-bin", usage_path, "exec", "--", "script.sh"],
            vec![
                "--usage-bin",
                usage_path,
                "complete-word",
                "--shell",
                "bash",
            ],
            vec![
                "--usage-bin",
                usage_path,
                "generate",
                "manpage",
                "-f",
                "a.kdl",
            ],
            vec![
                "--usage-bin",
                usage_path,
                "generate",
                "markdown",
                "-f",
                "a.kdl",
            ],
            vec![
                "--usage-bin",
                usage_path,
                "generate",
                "sdk",
                "--lang",
                "rust",
            ],
            vec!["--usage-bin", usage_path, "generate", "json", "-f", "a.kdl"],
        ] {
            let out = Command::new(bin)
                .args(&args)
                .output()
                .expect("run passthrough command");
            assert!(
                out.status.success(),
                "passthrough {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let stdout = String::from_utf8(out.stdout).expect("utf8 stdout");
            let expected_tail = args[2..].join(" ");
            assert_eq!(
                stdout.trim(),
                format!("FORWARDED:{expected_tail}"),
                "passthrough must forward exact args for {args:?}"
            );
        }

        let fail_out = Command::new(bin)
            .env("JDX_USAGE_BIN", usage_path)
            .args(["lint", "bad.kdl"])
            .output()
            .expect("run failing passthrough");
        assert_eq!(
            fail_out.status.code(),
            Some(17),
            "CLI must propagate child exit code 17 verbatim"
        );
    }

    #[test]
    fn cli_usage_symlink_wrapper_skips_self_and_guards_recursion() {
        let tmp = tempfile::tempdir().expect("tempdir for symlink wrapper");
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_usage-ide-completions"));
        let dir1 = tmp.path().join("bin1");
        let dir2 = tmp.path().join("bin2");
        std::fs::create_dir_all(&dir1).expect("create bin1");
        std::fs::create_dir_all(&dir2).expect("create bin2");

        let wrapper_link = dir1.join("usage");
        symlink(&bin, &wrapper_link).expect("symlink usage -> usage-ide-completions");
        let _real_usage = write_exec(&dir2, "usage", "#!/bin/sh\necho \"REAL_USAGE:$*\"\n");

        let layered_path = format!("{}:{}", dir1.display(), dir2.display());
        let ver_out = Command::new(&wrapper_link)
            .env("PATH", &layered_path)
            .env_remove("JDX_USAGE_BIN")
            .arg("--version")
            .output()
            .expect("invoke wrapper symlink as `usage --version`");
        assert!(
            ver_out.status.success(),
            "wrapper `usage --version` must succeed: {}",
            String::from_utf8_lossy(&ver_out.stderr)
        );
        assert_eq!(
            String::from_utf8(ver_out.stdout)
                .expect("utf8 stdout")
                .trim(),
            "REAL_USAGE:--version",
            "symlinked `usage` must skip itself in PATH and call real usage"
        );

        let recursive_out = Command::new(&wrapper_link)
            .env("PATH", dir1.display().to_string())
            .env_remove("JDX_USAGE_BIN")
            .args(["lint", "spec.usage.kdl"])
            .output()
            .expect("invoke recursive wrapper without real usage");
        assert!(
            !recursive_out.status.success(),
            "wrapper with no real usage on PATH must refuse recursion"
        );
        let stderr = String::from_utf8_lossy(&recursive_out.stderr);
        assert!(
            stderr.contains("usage_ide_completions::recursive_usage_binary"),
            "stderr must render recursive_usage_binary diagnostic: {stderr}"
        );
    }

    #[test]
    fn cli_renders_jdx_err_diagnostics_for_kdl_and_flag_errors() {
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");

        let bad_flag = Command::new(bin)
            .arg("--no-such-flag")
            .output()
            .expect("run with unknown flag");
        assert!(
            !bad_flag.status.success(),
            "unknown flag must exit non-zero"
        );
        let flag_stderr = String::from_utf8_lossy(&bad_flag.stderr);
        assert!(
            flag_stderr.contains("usage_ide_completions::cli::unknown_flag"),
            "CLI must render jdx-err diagnostic code for unknown flag: {flag_stderr}"
        );

        let mut child = Command::new(bin)
            .args(["--target", "warp", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn cli with broken KDL stdin");
        child
            .stdin
            .as_mut()
            .expect("stdin pipe")
            .write_all(b"name \"ok\"\narg \"unterminated\n")
            .expect("write broken kdl");
        let output = child.wait_with_output().expect("wait cli");
        assert!(!output.status.success(), "broken KDL must exit non-zero");
        let kdl_stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            kdl_stderr.contains("usage_ide_completions::invalid_kdl"),
            "CLI stderr must render invalid_kdl diagnostic code: {kdl_stderr}"
        );
    }
}
