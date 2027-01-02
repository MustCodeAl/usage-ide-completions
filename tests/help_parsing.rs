//! Integration tests for static `--help` parsing (`clap`, `cobra`, `click`, `argparse`, `usage`,
//! GNU), bounded recursive `--from-help` discovery, `.usage.kdl` emission, and shell delegation.

#[cfg(feature = "kdl")]
mod static_help_parsers {
    use usage_ide_completions::{
        IdeTarget, parse_help_text, render_from_help, render_from_kdl, render_kdl_from_help,
    };

    #[test]
    fn parses_clap_help_with_aliases_choices_defaults_and_ansi() {
        let help = "\x1b[1mFast workspace checker\x1b[0m\n\n\
\x1b[1;4mUsage:\x1b[0m acme [OPTIONS] <PATH> [COMMAND]\n\n\
Commands:\n\
  check   Run checks [aliases: c, chk]\n\
  deploy  Deploy artifacts\n\
  help    Print this message or the help of the given subcommand(s)\n\n\
Arguments:\n\
  <PATH>  Root workspace path\n\n\
Options:\n\
  -v, --verbose...             Increase logging verbosity\n\
  -f, --format <FORMAT>        Output format [default: json] [possible values: json, yaml, text]\n\
      --color[=<WHEN>]         Color mode [possible values: auto, always, never]\n\
  -h, --help                   Print help\n";

        let spec = parse_help_text("acme", help);
        assert_eq!(spec.bin, "acme", "clap binary name");
        assert_eq!(
            spec.about.as_deref(),
            Some("Fast workspace checker"),
            "ANSI-stripped clap about line"
        );
        let check = spec
            .cmd
            .subcommands
            .get("check")
            .expect("check subcommand must be parsed");
        assert_eq!(
            check.aliases,
            vec!["c".to_owned(), "chk".to_owned()],
            "clap [aliases: ...] must be extracted"
        );
        assert_eq!(
            check.help.as_deref(),
            Some("Run checks"),
            "alias tag must be stripped from subcommand description"
        );
        assert_eq!(spec.cmd.args.len(), 1, "one positional arg <PATH>");
        assert_eq!(spec.cmd.args[0].name, "path", "arg name lowercased");
        assert!(spec.cmd.args[0].required, "<PATH> must be required");
        assert_eq!(
            spec.cmd.args[0].help.as_deref(),
            Some("Root workspace path"),
            "Arguments: help merged onto Usage: positional"
        );

        let format_flag = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "format"))
            .expect("--format flag must exist");
        assert_eq!(format_flag.short, vec!['f'], "short flag -f");
        assert_eq!(
            format_flag.default,
            vec!["json".to_owned()],
            "default value extracted"
        );
        let choices = format_flag
            .arg
            .as_ref()
            .and_then(|arg| arg.choices.as_ref())
            .expect("possible values must populate choices");
        assert_eq!(
            choices.choices,
            vec!["json".to_owned(), "yaml".to_owned(), "text".to_owned()],
            "possible values preserved in order"
        );

        let verbose = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "verbose"))
            .expect("--verbose flag must exist");
        assert!(verbose.var, "--verbose... must be repeatable");

        let color = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "color"))
            .expect("--color flag must exist");
        assert!(color.value_optional, "--color[=<WHEN>] has optional value");

        let kdl = render_kdl_from_help("acme", help);
        let round_trip =
            render_from_kdl(&kdl, IdeTarget::Warp).expect("emitted KDL must parse back cleanly");
        assert!(
            round_trip.contains("name: \"acme\"") && round_trip.contains("\"check\""),
            "round-tripped Warp output must contain root and check subcommand"
        );
    }

    #[test]
    fn parses_cobra_help_with_global_flags_go_types_and_defaults() {
        let help = "\
Manage container workloads.

Usage:
  myctl [command]

Aliases:
  myctl, mc

Available Commands:
  completion  Generate the autocompletion script for the specified shell
  deploy      Deploy a service
  help        Help about any command

Flags:
      --config string     config file (default is $HOME/.myctl.yaml)
  -n, --namespace string  Target namespace (default \"default\")
  -v, --verbose           verbose output
  -h, --help              help for myctl

Global Flags:
      --kubeconfig string   path to the kubeconfig file

Use \"myctl [command] --help\" for more information about a command.
";

        let spec = parse_help_text("", help);
        assert_eq!(
            spec.bin, "myctl",
            "multi-line Usage: must infer binary name"
        );
        assert!(
            spec.cmd.subcommands.contains_key("deploy"),
            "Available Commands must populate subcommands"
        );

        let config = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "config"))
            .expect("--config flag must exist");
        assert_eq!(
            config.arg.as_ref().map(|arg| arg.name.as_str()),
            Some("config"),
            "generic Go type `string` must refine to flag name"
        );
        assert_eq!(
            config.default,
            vec!["$HOME/.myctl.yaml".to_owned()],
            "Cobra `(default is ...)` must strip `is ` prefix"
        );

        let ns = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "namespace"))
            .expect("--namespace flag must exist");
        assert_eq!(
            ns.default,
            vec!["default".to_owned()],
            "Cobra quoted default must be unquoted"
        );

        let kubeconfig = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "kubeconfig"))
            .expect("--kubeconfig global flag must exist");
        assert!(kubeconfig.global, "Global Flags must mark global=true");

        let carapace = render_from_help("myctl", help, IdeTarget::Carapace);
        assert!(
            carapace.contains("persistentflags:") && carapace.contains("--kubeconfig="),
            "Carapace output must emit global kubeconfig as persistent flag"
        );
    }

    #[test]
    fn parses_click_help_with_pipe_choices_required_and_boolean_pairs() {
        let help = "\
Usage: flask [OPTIONS] COMMAND [ARGS]...

  A general utility script for Flask applications.

Options:
  -e, --env-file FILE           Load environment variables from this file.  [required]
  --format [json|yaml|text]     Output format.  [default: text]
  --debug / --no-debug          Enable or disable debug mode.
  --help                        Show this message and exit.

Commands:
  routes  Show the routes for the app.
  run     Run a development server.
";

        let spec = parse_help_text("", help);
        assert_eq!(spec.bin, "flask", "Click Usage: binary inferred");
        assert_eq!(
            spec.about.as_deref(),
            Some("A general utility script for Flask applications."),
            "post-Usage indented Click description captured"
        );
        assert!(
            spec.cmd.subcommands.contains_key("routes") && spec.cmd.subcommands.contains_key("run"),
            "Click subcommands captured"
        );

        let env_file = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "env-file"))
            .expect("--env-file must exist");
        assert!(env_file.required, "[required] must mark flag required");

        let format = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "format"))
            .expect("--format must exist");
        let choices = format
            .arg
            .as_ref()
            .and_then(|arg| arg.choices.as_ref())
            .expect("pipe-separated inline choices must be extracted");
        assert_eq!(
            choices.choices,
            vec!["json".to_owned(), "yaml".to_owned(), "text".to_owned()],
            "Click [json|yaml|text] choices preserved"
        );

        let debug = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "debug"))
            .expect("--debug flag must exist");
        assert!(
            debug.arg.is_none(),
            "Click `--debug / --no-debug` must not create a bogus flag argument"
        );
    }

    #[test]
    fn parses_argparse_help_with_subparsers_and_wrapped_options() {
        let help = "\
usage: pytool [-h] [-v] [--mode {fast,slow}] [-o OUTPUT] {build,test} ...

Build and test Python packages.

positional arguments:
  {build,test}
    build               Build distribution archives
    test                Run the test suite

options:
  -h, --help            show this help message and exit
  -v, --verbose         enable verbose logging
  --mode {fast,slow}    execution mode
  -o OUTPUT, --output OUTPUT
                        output file path
";

        let spec = parse_help_text("", help);
        assert_eq!(spec.bin, "pytool", "argparse binary inferred");
        assert!(
            spec.cmd.args.is_empty(),
            "argparse subparser group must not become a positional arg"
        );
        assert!(
            spec.cmd.subcommands.contains_key("build") && spec.cmd.subcommands.contains_key("test"),
            "argparse subparsers under positional arguments must become subcommands"
        );

        let mode = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "mode"))
            .expect("--mode flag must exist");
        let choices = mode
            .arg
            .as_ref()
            .and_then(|arg| arg.choices.as_ref())
            .expect("brace choices must be parsed");
        assert_eq!(
            choices.choices,
            vec!["fast".to_owned(), "slow".to_owned()],
            "argparse {{fast,slow}} choices preserved"
        );

        let output = spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "output"))
            .expect("--output flag must exist");
        assert_eq!(output.short, vec!['o'], "short -o paired with --output");
        assert_eq!(
            output.help.as_deref(),
            Some("output file path"),
            "wrapped next-line option description attached"
        );
    }

    #[test]
    fn parses_usage_and_gnu_categorized_help_output() {
        let usage_help = "\
Usage: demo [OPTIONS] check <TARGET>

Options:
  -o --output <FILE>  Write output file
  -h --help           Show help
";
        let usage_spec = parse_help_text("check", usage_help);
        assert_eq!(
            usage_spec.cmd.args.len(),
            1,
            "subcommand name in Usage: must not be parsed as positional arg"
        );
        assert_eq!(
            usage_spec.cmd.args[0].name, "target",
            "only <TARGET> is parsed"
        );
        let out_flag = usage_spec
            .cmd
            .flags
            .iter()
            .find(|flag| flag.long.iter().any(|l| l == "output"))
            .expect("space-separated `-o --output <FILE>` must parse");
        assert_eq!(out_flag.short, vec!['o'], "short -o preserved");
        assert_eq!(
            out_flag.arg.as_ref().map(|arg| arg.name.as_str()),
            Some("file"),
            "arg <FILE> preserved"
        );

        let gnu_help = "\
Usage: mygrep [OPTION]... PATTERNS [FILE]...
Search for PATTERNS in each FILE.

Pattern selection and interpretation:
  -E, --extended-regexp     PATTERNS are extended regular expressions
  -e, --regexp=PATTERNS     use PATTERNS for matching

Miscellaneous:
      --color[=WHEN]        use markers to highlight the matching strings
  -v, --invert-match        select non-matching lines

Report bugs to: bug-mygrep@example.org
";
        let gnu_spec = parse_help_text("", gnu_help);
        assert_eq!(gnu_spec.bin, "mygrep", "GNU binary name inferred");
        assert_eq!(
            gnu_spec.cmd.args.len(),
            2,
            "PATTERNS and [FILE]... parsed from GNU Usage:"
        );
        assert!(gnu_spec.cmd.args[0].required, "PATTERNS is required");
        assert!(
            !gnu_spec.cmd.args[1].required && gnu_spec.cmd.args[1].var,
            "[FILE]... is optional and variadic"
        );
        assert!(
            gnu_spec
                .cmd
                .flags
                .iter()
                .any(|f| f.long.iter().any(|l| l == "extended-regexp")),
            "GNU categorized section flags must be parsed"
        );
        assert!(
            gnu_spec
                .cmd
                .flags
                .iter()
                .any(|f| f.long.iter().any(|l| l == "invert-match")),
            "GNU Miscellaneous section flags must be parsed"
        );

        let kdl = render_kdl_from_help("mygrep", gnu_help);
        let nu = render_from_kdl(&kdl, IdeTarget::Nushell)
            .expect("GNU-derived KDL must render cleanly to Nushell");
        assert!(
            nu.contains("--extended-regexp") && nu.contains("--invert-match"),
            "Nushell output must include GNU flags"
        );
    }
}

#[cfg(all(feature = "kdl", unix))]
mod live_help_discovery {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use usage_ide_completions::{
        HelpDiscoverOptions, IdeTarget, UsageIdeCompletionsError, discover_from_help,
        render_from_help_app, render_kdl_from_help_app,
    };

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

    fn nested_cli_script() -> &'static str {
        r#"#!/bin/sh
case "$*" in
  "--help")
    cat <<'EOF'
Nested test CLI

Usage: nestcli [OPTIONS] <COMMAND>

Commands:
  db      Database tools
  status  Show status
  help    Print help

Options:
  -v, --verbose  Verbose output
EOF
    ;;
  "db --help")
    cat <<'EOF'
Usage: nestcli db [OPTIONS] <COMMAND>

Commands:
  migrate  Run migrations

Options:
  -u, --url <URL>  Database URL
EOF
    ;;
  "db migrate --help")
    cat <<'EOF'
Usage: nestcli db migrate [OPTIONS] <COMMAND>

Commands:
  up  Apply pending migrations

Options:
  --dry-run  Preview SQL changes
EOF
    ;;
  "db migrate up --help")
    cat <<'EOF'
Usage: nestcli db migrate up [OPTIONS]

Options:
  --steps <N>  Number of migrations
EOF
    ;;
  "status --help")
    cat <<'EOF'
Usage: nestcli status [OPTIONS]

Options:
  --json  Emit JSON
EOF
    ;;
  *)
    exit 1
    ;;
esac
"#
    }

    #[test]
    fn discovers_nested_subcommands_respecting_max_depth_and_max_commands() {
        let tmp = tempfile::tempdir().expect("tempdir for nested help cli");
        let cli = write_exec(tmp.path(), "nestcli", nested_cli_script());

        let depth0 = discover_from_help(&cli, &HelpDiscoverOptions::new().with_max_depth(0))
            .expect("depth 0 help discovery should succeed");
        let db0 = depth0.cmd.subcommands.get("db").expect("db listed at root");
        assert!(
            db0.subcommands.is_empty(),
            "max_depth(0) must not recurse into subcommand help"
        );

        let depth1 = discover_from_help(&cli, &HelpDiscoverOptions::new().with_max_depth(1))
            .expect("depth 1 help discovery should succeed");
        let db1 = depth1.cmd.subcommands.get("db").expect("db present");
        let migrate1 = db1
            .subcommands
            .get("migrate")
            .expect("migrate discovered at depth 1");
        assert!(
            migrate1.subcommands.is_empty(),
            "max_depth(1) must stop before probing `db migrate --help`"
        );

        let full = render_kdl_from_help_app(&cli, &HelpDiscoverOptions::new().with_max_depth(3))
            .expect("depth 3 KDL help discovery should succeed");
        assert_eq!(full.bin_name, "nestcli", "bin name derived from executable");
        assert!(
            full.raw_kdl.contains("cmd up") && full.raw_kdl.contains("--steps"),
            "depth 3 KDL must contain nested `db migrate up --steps`"
        );

        let limited = discover_from_help(
            &cli,
            &HelpDiscoverOptions::new()
                .with_max_depth(3)
                .with_max_commands(2),
        )
        .expect("max_commands budget must succeed");
        let total_leaf_flags: usize = limited
            .cmd
            .subcommands
            .values()
            .map(|sub| sub.flags.len())
            .sum();
        assert_eq!(
            total_leaf_flags, 1,
            "max_commands(2) allows root + 1 subcommand probe"
        );

        let rendered = render_from_help_app(
            &cli,
            IdeTarget::Warp,
            &HelpDiscoverOptions::new().with_max_depth(2),
        )
        .expect("render_from_help_app should produce Warp TS");
        assert!(
            rendered.content.contains("\"migrate\"") && rendered.content.contains("--dry-run"),
            "Warp output must include recursively discovered subcommands and flags"
        );
    }

    #[test]
    fn handles_help_fallbacks_stderr_timeout_and_missing_binary() {
        let tmp = tempfile::tempdir().expect("tempdir for fallback help tests");
        let stderr_cli = write_exec(
            tmp.path(),
            "stderr-only",
            r#"#!/bin/sh
if [ "$1" = "-h" ]; then
  echo "Usage: stderr-only [OPTIONS]" >&2
  echo "Options:" >&2
  echo "  -q, --quiet  Suppress logs" >&2
  exit 2
fi
exit 1
"#,
        );
        let spec = discover_from_help(&stderr_cli, &HelpDiscoverOptions::new())
            .expect("-h stderr fallback must succeed");
        assert!(
            spec.cmd
                .flags
                .iter()
                .any(|f| f.long.iter().any(|l| l == "quiet")),
            "stderr help fallback must parse --quiet"
        );

        let missing = discover_from_help(
            tmp.path().join("does-not-exist"),
            &HelpDiscoverOptions::new(),
        );
        assert!(
            matches!(
                missing,
                Err(UsageIdeCompletionsError::HelpDiscoveryFailed { .. })
            ),
            "missing binary must return HelpDiscoveryFailed"
        );

        let slow = write_exec(tmp.path(), "slow-help", "#!/bin/sh\nsleep 2\n");
        let timed_out = discover_from_help(
            &slow,
            &HelpDiscoverOptions::new().with_timeout(Duration::from_millis(80)),
        );
        assert!(
            matches!(
                timed_out,
                Err(UsageIdeCompletionsError::HelpDiscoveryFailed { ref reason, .. })
                if reason.contains("timed out")
            ),
            "slow binary must time out with HelpDiscoveryFailed"
        );
    }
}

#[cfg(all(feature = "cli", unix))]
mod cli_help_discovery {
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

    #[test]
    fn cli_from_help_and_help_file_emit_kdl_and_ide_specs() {
        let tmp = tempfile::tempdir().expect("tempdir for cli help e2e");
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");

        let fake_app = write_exec(
            tmp.path(),
            "widget",
            r#"#!/bin/sh
if [ "$1" = "--help" ]; then
  printf 'Widget CLI\n\nUsage: widget [OPTIONS] <COMMAND>\n\nCommands:\n  build  Build project\n\nOptions:\n  -v, --verbose  Verbose logs\n'
elif [ "$1" = "build" ] && [ "$2" = "--help" ]; then
  printf 'Usage: widget build [OPTIONS]\n\nOptions:\n  --release  Release build\n'
else
  exit 1
fi
"#,
        );

        let kdl_out = Command::new(bin)
            .args([
                "--from-help",
                fake_app.to_str().expect("utf8 path"),
                "--help-max-depth",
                "2",
                "--target",
                "kdl",
            ])
            .output()
            .expect("run --from-help --target kdl");
        assert!(
            kdl_out.status.success(),
            "--from-help --target kdl failed: {}",
            String::from_utf8_lossy(&kdl_out.stderr)
        );
        let kdl_stdout = String::from_utf8(kdl_out.stdout).expect("utf8 kdl stdout");
        assert!(
            kdl_stdout.contains("bin widget")
                && kdl_stdout.contains("cmd build")
                && kdl_stdout.contains("--release"),
            "emitted KDL must contain bin, subcommand, and subcommand flag"
        );

        let help_file = tmp.path().join("help.txt");
        std::fs::write(
            &help_file,
            "Usage: mytool [OPTIONS] <FILE>\n\nOptions:\n  -q, --quiet  Be quiet\n",
        )
        .expect("write help.txt");
        let file_out = Command::new(bin)
            .args([
                "--help-file",
                help_file.to_str().expect("utf8 help file path"),
                "--target",
                "warp",
            ])
            .output()
            .expect("run --help-file");
        assert!(file_out.status.success(), "--help-file must succeed");
        let warp_ts = String::from_utf8(file_out.stdout).expect("utf8 warp stdout");
        assert!(
            warp_ts.contains("name: \"mytool\"") && warp_ts.contains("\"--quiet\""),
            "--help-file must infer `mytool` from Usage: rather than filename `help`"
        );
    }

    #[test]
    fn cli_generate_completion_from_help_pipes_kdl_to_usage() {
        let tmp = tempfile::tempdir().expect("tempdir for generate completion --from-help");
        let bin = env!("CARGO_BIN_EXE_usage-ide-completions");

        let fake_app = write_exec(
            tmp.path(),
            "widget",
            r#"#!/bin/sh
if [ "$1" = "--help" ]; then
  printf 'Widget CLI\n\nUsage: widget [OPTIONS] <COMMAND>\n\nCommands:\n  build  Build project\n'
elif [ "$1" = "build" ] && [ "$2" = "--help" ]; then
  printf 'Usage: widget build [OPTIONS]\n\nOptions:\n  --release  Release build\n'
else
  exit 1
fi
"#,
        );

        let gen_spaced = Command::new(bin)
            .args([
                "generate",
                "completion",
                "warp",
                "widget",
                "--from-help",
                fake_app.to_str().expect("utf8 path"),
                "--help-max-depth",
                "1",
            ])
            .output()
            .expect("run generate completion --from-help <BIN>");
        assert!(
            gen_spaced.status.success(),
            "space-separated --from-help <BIN> in generate completion failed: {}",
            String::from_utf8_lossy(&gen_spaced.stderr)
        );
        let spaced_ts = String::from_utf8(gen_spaced.stdout).expect("utf8 warp stdout");
        assert!(
            spaced_ts.contains("\"--release\""),
            "generate completion --from-help <BIN> must discover subcommand flags"
        );

        let stdin_capture = tmp.path().join("piped.usage.kdl");
        let args_capture = tmp.path().join("usage_args.txt");
        let fake_usage = write_exec(
            tmp.path(),
            "fake-usage",
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\ncat > '{}'\nprintf '# bash completion from piped KDL\\n'\n",
                args_capture.display(),
                stdin_capture.display()
            ),
        );
        let piped = Command::new(bin)
            .args([
                "generate",
                "completion",
                "bash",
                "widget",
                &format!("--from-help={}", fake_app.display()),
                "--usage-bin",
                fake_usage.to_str().expect("utf8 fake-usage path"),
            ])
            .output()
            .expect("run generate completion bash --from-help");
        assert!(
            piped.status.success(),
            "piping --from-help KDL to fake usage failed: {}",
            String::from_utf8_lossy(&piped.stderr)
        );
        let piped_kdl = std::fs::read_to_string(&stdin_capture).expect("captured piped KDL");
        assert!(
            piped_kdl.contains("cmd build") && piped_kdl.contains("--release"),
            "generated KDL must be piped to `usage generate completion bash --file -`"
        );
        let captured_args = std::fs::read_to_string(&args_capture).expect("captured usage args");
        assert!(
            captured_args.contains("--file\n-"),
            "delegated usage invocation must receive `--file -`: {captured_args}"
        );
    }
}
