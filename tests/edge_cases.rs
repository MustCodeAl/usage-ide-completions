//! Edge-case integration tests for quoting, shadowing, collisions, deep nesting, and CLI errors.

use std::ffi::OsStr;

use serde_json::json;
use usage_ide_completions::{
    IdeTarget, render, render_carapace_spec, render_fig_json_value, render_nushell_externs,
    workflows_from_spec,
};
use usage_rs::{Cli, Subcommands, ValueEnum};

#[derive(Debug, Cli)]
#[usage(bin = "bare")]
struct EmptyCli;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum FlagMode {
    Fast,
    Safe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ArgMode {
    Local,
    Remote,
}

#[derive(Debug, Cli)]
#[usage(bin = "deep", about = "Line1\r\nLine2\t\x07\u{2028}end")]
struct DeepCli {
    /// Root global format flag.
    #[usage(short = 'f', long, global)]
    format: Option<String>,

    /// Root global silent flag.
    #[usage(short = 's', long, global)]
    silent: bool,

    #[usage(subcommand)]
    cmd: DeepCmd,
}

#[derive(Debug, Subcommands)]
enum DeepCmd {
    /// Same name as root binary to test tag deduplication.
    Deep {
        #[usage(subcommand)]
        nested: MidCmd,
    },
}

#[derive(Debug, Subcommands)]
enum MidCmd {
    /// Intermediate level that shadows global `--format` and adds a new global.
    Mid {
        /// Local override of global `--format`.
        #[usage(long)]
        format: Option<String>,

        /// Mid-level global flag inherited by leaf.
        #[usage(long, global)]
        region: Option<String>,

        #[usage(subcommand)]
        leaf: LeafCmd,
    },
}

#[derive(Debug, Subcommands)]
enum LeafCmd {
    /// Leaf command with shadowing, colliding completers, and YAML keyword flag.
    Run {
        /// Shadows root `-s` short flag.
        #[usage(short = 's', long)]
        strict: bool,

        /// Flag named `true` to verify YAML key quoting.
        #[usage(long = "true", value_enum)]
        truthy: Option<FlagMode>,

        /// Flag sharing name `mode` with positional argument.
        #[usage(long, value_enum)]
        mode: FlagMode,

        /// Positional sharing name `mode` with `--mode`.
        #[usage(value_enum)]
        arg_mode: ArgMode,

        /// Colliding sanitized positional argument names.
        #[usage(name = "foo-bar")]
        first_item: String,

        /// Second positional colliding after sanitization.
        #[usage(name = "foo_bar")]
        second_item: String,
    },
}

#[test]
fn deep_cli_fixture_parses_nested_command() {
    let argv: Vec<&OsStr> = [
        "deep", "--format", "root", "-s", "deep", "mid", "--format", "mid", "--region", "us",
        "run", "-s", "--true", "fast", "--mode", "safe", "remote", "one", "two",
    ]
    .iter()
    .map(OsStr::new)
    .collect();
    let parsed = DeepCli::try_parse_from(&argv).expect("nested DeepCli invocation should parse");
    assert!(parsed.format.is_some(), "root format populated");
    assert!(parsed.silent, "root silent");
    let DeepCmd::Deep {
        nested:
            MidCmd::Mid {
                format,
                region,
                leaf:
                    LeafCmd::Run {
                        strict,
                        truthy,
                        mode,
                        arg_mode,
                        first_item,
                        second_item,
                    },
            },
    } = parsed.cmd;
    assert_eq!(format.as_deref(), Some("mid"), "mid format");
    assert_eq!(region.as_deref(), Some("us"), "mid region");
    assert!(strict, "leaf strict");
    assert_eq!(truthy, Some(FlagMode::Fast), "leaf truthy");
    assert_eq!(mode, FlagMode::Safe, "leaf mode");
    assert_eq!(arg_mode, ArgMode::Remote, "leaf arg_mode");
    assert_eq!(first_item, "one", "first positional");
    assert_eq!(second_item, "two", "second positional");
}

#[test]
fn empty_cli_renders_cleanly_across_all_targets() {
    let spec = EmptyCli::spec();
    for &target in IdeTarget::ALL {
        let out = render(spec, target);
        assert!(
            out.contains("bare"),
            "empty CLI output for {target} must include binary name"
        );
    }

    let json_val = render_fig_json_value(spec);
    assert_eq!(
        json_val,
        json!({ "name": "bare" }),
        "empty Fig JSON should have only name"
    );

    let workflows = workflows_from_spec(spec);
    assert_eq!(workflows.len(), 1, "empty CLI produces one root workflow");
    assert_eq!(workflows[0].command, "bare", "empty CLI workflow command");
    assert_eq!(
        workflows[0].description, "Run `bare`",
        "empty CLI workflow uses fallback description"
    );
    assert_eq!(workflows[0].tags, vec!["bare"], "empty CLI workflow tag");
}

#[test]
fn deep_nesting_shadowing_collisions_and_special_escaping() {
    let spec = DeepCli::spec();

    let warp_ts = render(spec, IdeTarget::Warp);
    assert!(
        warp_ts.contains("description: \"Line1\\r\\nLine2\\t\\u0007\\u2028end\","),
        "warp TS must escape CRLF, tab, control char, and U+2028"
    );

    let carapace = render_carapace_spec(spec);
    assert!(
        carapace.contains("\"true\": [\"fast\", \"safe\"]"),
        "Carapace YAML must quote reserved scalar key `true`, got:\n{carapace}"
    );

    let nu = render_nushell_externs(spec);
    assert!(
        nu.contains("# Line1 Line2"),
        "Nushell comment should collapse CRLF into a single space"
    );

    let mid_start = nu
        .find("export extern \"deep deep mid\" [")
        .expect("mid extern block");
    let leaf_start = nu
        .find("export extern \"deep deep mid run\" [")
        .expect("leaf extern block");
    let mid_block = &nu[mid_start..leaf_start];
    assert_eq!(
        mid_block
            .lines()
            .filter(|line| line.trim_start().starts_with("--format"))
            .count(),
        1,
        "mid local --format must shadow inherited root --format"
    );
    assert!(
        mid_block.contains("--silent(-s)"),
        "mid must inherit unshadowed root --silent"
    );

    let leaf_block = &nu[leaf_start..];
    assert!(
        leaf_block.contains("--strict(-s)"),
        "leaf defines local --strict(-s)"
    );
    assert!(
        !leaf_block.contains("--silent(-s)"),
        "leaf -s must shadow inherited root --silent(-s)"
    );
    assert!(
        leaf_block.contains("--region: string"),
        "leaf must inherit mid-level global --region"
    );
    assert!(
        leaf_block.contains("  foo_bar: string") && leaf_block.contains("  foo_bar_2: string"),
        "colliding sanitized positional names must deduplicate in Nushell:\n{leaf_block}"
    );

    let workflows = workflows_from_spec(spec);
    assert_eq!(workflows.len(), 1, "one leaf workflow");
    assert_eq!(
        workflows[0].tags,
        vec!["deep"],
        "duplicate tag equal to binary name must be deduplicated"
    );
    assert_eq!(
        workflows[0].command,
        "deep deep mid run --mode {{mode}} {{arg_mode}} {{foo_bar}} {{foo_bar_2}}",
        "workflow variables must deduplicate colliding sanitized arg names"
    );
}

#[cfg(feature = "kdl")]
#[test]
fn kdl_disambiguates_flag_and_arg_choice_completer_collision_and_blank_bin() {
    let kdl = r#"
name ""
bin ""
cmd "run" {
    flag "--mode <mode>" {
        arg "<mode>" {
            choices "fast" "safe"
        }
    }
    arg "<mode>" {
        choices "local" "remote"
    }
}
"#;
    let nu = usage_ide_completions::render_from_kdl(kdl, IdeTarget::Nushell)
        .expect("render KDL to Nushell");
    assert!(
        nu.contains("export extern \"cli\" ["),
        "blank name/bin should fall back to `cli`"
    );
    assert!(
        nu.contains("def \"nu-complete cli run mode\" [] {\n  [\"fast\" \"safe\"]\n}"),
        "flag completer keeps base name"
    );
    assert!(
        nu.contains("def \"nu-complete cli run mode_arg\" [] {\n  [\"local\" \"remote\"]\n}"),
        "colliding positional arg completer gets _arg suffix"
    );
    assert!(
        nu.contains("  --mode: string@\"nu-complete cli run mode\""),
        "flag references flag completer"
    );
    assert!(
        nu.contains("  mode: string@\"nu-complete cli run mode_arg\""),
        "arg references disambiguated arg completer"
    );
}

#[cfg(feature = "kdl")]
#[test]
fn kdl_hides_hidden_aliases_and_preserves_short_only_conflicts() {
    let kdl = r#"
name "tool"
bin "tool"
cmd "remove" {
    alias "rm"
    alias "del" hide=#true
    flag "-a" help="Alpha" conflicts="-b"
    flag "-b" help="Beta" requires="-a"
}
"#;
    let json_text = usage_ide_completions::render_from_kdl(kdl, IdeTarget::InshellisenseJson)
        .expect("render KDL to JSON");
    let parsed: serde_json::Value = serde_json::from_str(&json_text).expect("valid JSON");
    let sub = &parsed["subcommands"][0];
    assert_eq!(
        sub["name"],
        json!(["remove", "rm"]),
        "hidden command alias `del` must be excluded"
    );
    assert_eq!(
        sub["options"][0]["exclusiveOn"],
        json!(["-b"]),
        "short-only conflict resolves to -b"
    );
    assert_eq!(
        sub["options"][1]["dependsOn"],
        json!(["-a"]),
        "short-only requires resolves to -a"
    );
}

#[cfg(feature = "cli")]
#[test]
fn cli_binary_handles_stdin_dash_double_dash_and_error_paths() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let bin = env!("CARGO_BIN_EXE_usage-ide-completions");
    let minimal_kdl = "name \"mini\"\nbin \"mini\"\n";

    let mut child = Command::new(bin)
        .args(["-t=inshellisense-json", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn binary for `-` stdin test");
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(minimal_kdl.as_bytes())
            .expect("write minimal KDL to stdin");
    }
    let out = child.wait_with_output().expect("wait for `-` stdin child");
    assert!(out.status.success(), "explicit `-` stdin must succeed");
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid stdout JSON");
    assert_eq!(parsed["name"], "mini", "stdin `-` rendered expected spec");

    let tmp = tempfile::tempdir().expect("tempdir");
    let dash_file = tmp.path().join("-weird.usage.kdl");
    std::fs::write(&dash_file, minimal_kdl).expect("write dash file");
    let dash_out = Command::new(bin)
        .args(["--target=carapace", "--"])
        .arg(&dash_file)
        .output()
        .expect("run with `--` and hyphen filename");
    assert!(
        dash_out.status.success(),
        "hyphen-prefixed filename after `--` must succeed"
    );
    assert!(
        String::from_utf8(dash_out.stdout)
            .expect("utf8 stdout")
            .contains("name: \"mini\""),
        "dash file output must contain mini"
    );

    for (args, expected_err) in [
        (&["--target"][..], "missing value after --target"),
        (&["--out"][..], "missing value after --out"),
        (&["--bogus"][..], "unknown flag '--bogus'"),
        (&["a.kdl", "b.kdl"][..], "unexpected extra argument 'b.kdl'"),
        (&["/nonexistent/path/spec.usage.kdl"][..], "failed reading"),
    ] {
        let res = Command::new(bin)
            .args(args)
            .output()
            .expect("run error case");
        assert!(!res.status.success(), "args {args:?} should exit non-zero");
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            stderr.contains(expected_err),
            "args {args:?} stderr `{stderr}` missing `{expected_err}`"
        );
    }

    let mut bad_kdl = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn binary for invalid KDL test");
    if let Some(mut stdin) = bad_kdl.stdin.take() {
        stdin
            .write_all(b"cmd { broken")
            .expect("write invalid KDL to stdin");
    }
    let bad_out = bad_kdl.wait_with_output().expect("wait for invalid KDL");
    assert!(!bad_out.status.success(), "invalid KDL must exit non-zero");
    assert!(
        String::from_utf8_lossy(&bad_out.stderr).contains("failed to parse Usage KDL"),
        "invalid KDL must report parse failure"
    );
}
