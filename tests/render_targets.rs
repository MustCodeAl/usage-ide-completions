//! Integration tests covering every IDE-style completion target, options, edge cases,
//! Usage KDL round-trips (`kdl` feature), and the standalone binary (`cli` feature).

use std::path::PathBuf;

use serde_json::{Value, json};
use usage_ide_completions::{
    FigDialect, FigOptions, HeaderComment, IdeTarget, ModuleExport, UsageIdeCompletionsError,
    WarpWorkflow, WarpWorkflowArg, render, render_carapace_spec, render_fig_json_value,
    render_fig_spec, render_nushell_externs, render_warp_workflows_yaml, workflows_from_spec,
};
use usage_rs::{Cli, Subcommands, ValueEnum};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    Json,
    Yaml,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum TargetEnv {
    Dev,
    Staging,
    Prod,
}

#[derive(Debug, Cli)]
#[usage(
    bin = "acme",
    about = "Manage \"workspace\" builds\nwith safe escaping \\ and hints"
)]
#[expect(
    dead_code,
    reason = "Fields are exercised via AcmeCli::spec() metadata"
)]
struct AcmeCli {
    /// Increase verbosity (-v, -vv).
    #[usage(short, long, global, count)]
    verbose: u8,

    /// Path to config file.
    #[usage(short, long, global, value_hint = usage_rs::ValueHint::FilePath)]
    config: Option<PathBuf>,

    /// Hidden root flag omitted from completions.
    #[usage(long, hide)]
    internal_debug: bool,

    #[usage(subcommand)]
    cmd: AcmeCmd,
}

#[derive(Debug, Subcommands)]
#[expect(
    dead_code,
    reason = "Variants are exercised via AcmeCli::spec() metadata"
)]
enum AcmeCmd {
    /// Run checks on a workspace directory.
    #[usage(alias = "c", visible_alias = "chk")]
    Check {
        /// Output format for reports.
        #[usage(short, long, value_enum)]
        format: Option<OutputFormat>,

        /// Suppress non-error output.
        #[usage(short, long, conflicts = "--timings")]
        quiet: bool,

        /// Write report to file.
        #[usage(short, long, value_hint = usage_rs::ValueHint::FilePath)]
        output: Option<PathBuf>,

        /// Include timing details (requires --output).
        #[usage(long, requires = "--output")]
        timings: bool,

        /// Filter tags (repeatable).
        #[usage(short = 't', long)]
        tag: Vec<String>,

        /// Optional color mode with default missing value.
        #[usage(long, default_missing = "always")]
        color: Option<String>,

        /// Short-only port flag.
        #[usage(short = 'p')]
        port: Option<u16>,

        /// Workspace directory to inspect.
        #[usage(value_hint = usage_rs::ValueHint::DirPath)]
        workspace: PathBuf,

        /// Extra source files to check.
        #[usage(value_hint = usage_rs::ValueHint::FilePath)]
        files: Vec<PathBuf>,
    },

    /// Deploy a release artifact.
    #[usage(alias = "d")]
    Deploy {
        /// Target environment (required with equals).
        #[usage(short, long, value_enum, require_equals)]
        env: TargetEnv,

        /// Executable hook command to run after deploy.
        #[usage(long, value_hint = usage_rs::ValueHint::CommandName)]
        hook: Option<String>,

        /// Artifact file to upload.
        #[usage(value_hint = usage_rs::ValueHint::FilePath)]
        artifact: PathBuf,

        /// Hidden positional argument omitted from completions.
        #[usage(hide)]
        internal_arg: Option<String>,
    },

    /// Manage local caches.
    Cache {
        #[usage(subcommand)]
        action: CacheCmd,
    },

    /// Hidden maintenance subcommand omitted from completions.
    #[usage(hide)]
    InternalMaintenance,
}

#[derive(Debug, Subcommands)]
#[expect(
    dead_code,
    reason = "Variants are exercised via AcmeCli::spec() metadata"
)]
enum CacheCmd {
    /// Permanently delete cached build artifacts.
    #[usage(effect = "destructive", alias = "rm")]
    Clear {
        /// Force deletion without confirmation.
        #[usage(short, long, effect = "destructive")]
        force: bool,

        /// Cache directory to clear.
        #[usage(value_hint = usage_rs::ValueHint::DirPath)]
        dir: Option<PathBuf>,
    },

    /// Show cache disk usage.
    #[usage(effect = "read")]
    Stats,
}

#[derive(Debug, Cli)]
#[usage(bin = "solo", about = "Single-command utility")]
#[expect(
    dead_code,
    reason = "Fields are exercised via SoloCli::spec() metadata"
)]
struct SoloCli {
    /// Input file path.
    #[usage(value_hint = usage_rs::ValueHint::FilePath)]
    input: PathBuf,
}

fn find_by_name<'a>(items: &'a Value, expected: &str) -> Option<&'a Value> {
    items.as_array()?.iter().find(|entry| match &entry["name"] {
        Value::String(name) => name == expected,
        Value::Array(names) => names.iter().any(|n| n.as_str() == Some(expected)),
        _ => false,
    })
}

#[test]
fn target_parsing_display_and_extensions() {
    assert_eq!(IdeTarget::ALL.len(), 7);
    assert_eq!(IdeTarget::parse("warp").ok(), Some(IdeTarget::Warp));
    assert_eq!(IdeTarget::parse("WARP-FIG").ok(), Some(IdeTarget::Warp));
    assert_eq!(
        IdeTarget::parse("inshellisense").ok(),
        Some(IdeTarget::Inshellisense)
    );
    assert_eq!(
        IdeTarget::parse("inshellisense-json").ok(),
        Some(IdeTarget::InshellisenseJson)
    );
    assert_eq!(
        IdeTarget::parse("fig-json").ok(),
        Some(IdeTarget::InshellisenseJson)
    );
    assert_eq!(IdeTarget::parse("carapace").ok(), Some(IdeTarget::Carapace));
    assert_eq!(IdeTarget::parse("nu").ok(), Some(IdeTarget::Nushell));
    assert_eq!(IdeTarget::parse("nushell").ok(), Some(IdeTarget::Nushell));
    assert_eq!(
        IdeTarget::parse("warp-workflows").ok(),
        Some(IdeTarget::WarpWorkflows)
    );
    assert_eq!(IdeTarget::parse("fig").ok(), Some(IdeTarget::Fig));
    assert_eq!(IdeTarget::parse("withfig").ok(), Some(IdeTarget::Fig));

    for &target in IdeTarget::ALL {
        let roundtrip: Result<IdeTarget, _> = target.to_string().parse();
        assert_eq!(roundtrip.ok(), Some(target));
    }

    assert_eq!(IdeTarget::Warp.file_extension(), "ts");
    assert_eq!(IdeTarget::Inshellisense.file_extension(), "ts");
    assert_eq!(IdeTarget::Fig.file_extension(), "ts");
    assert_eq!(IdeTarget::InshellisenseJson.file_extension(), "json");
    assert_eq!(IdeTarget::Carapace.file_extension(), "yaml");
    assert_eq!(IdeTarget::WarpWorkflows.file_extension(), "yaml");
    assert_eq!(IdeTarget::Nushell.file_extension(), "nu");

    let err = IdeTarget::parse("bogus");
    assert!(matches!(
        err,
        Err(UsageIdeCompletionsError::UnknownTarget(ref s)) if s == "bogus"
    ));
}

#[test]
fn renders_warp_inshellisense_and_fig_typescript_specs() {
    let spec = AcmeCli::spec();

    let warp_ts = render(spec, IdeTarget::Warp);
    assert!(warp_ts.starts_with(
        "// Auto-generated by usage-ide-completions (Warp Terminal / withfig/autocomplete Fig.Spec)."
    ));
    assert!(warp_ts.contains("const completionSpec: Fig.Spec = {"));
    assert!(warp_ts.contains("name: \"acme\","));
    assert!(warp_ts.contains(
        "description: \"Manage \\\"workspace\\\" builds\\nwith safe escaping \\\\ and hints\","
    ));
    assert!(warp_ts.contains("name: [\"check\", \"c\", \"chk\"]"));
    assert!(warp_ts.contains("isPersistent: true,"));
    assert!(warp_ts.contains("isRepeatable: true,"));
    assert!(warp_ts.contains("isRequired: true,"));
    assert!(warp_ts.contains("isDangerous: true,"));
    assert!(warp_ts.contains("requiresSeparator: true,"));
    assert!(warp_ts.contains("exclusiveOn: [\"--timings\"],"));
    assert!(warp_ts.contains("dependsOn: [\"--output\"],"));
    assert!(warp_ts.contains("suggestions: [\"json\", \"yaml\", \"text\"],"));
    assert!(warp_ts.contains("suggestions: [\"dev\", \"staging\", \"prod\"],"));
    assert!(warp_ts.contains("template: \"folders\","));
    assert!(warp_ts.contains("template: \"filepaths\","));
    assert!(warp_ts.contains("isOptional: true,"));
    assert!(warp_ts.contains("isVariadic: true,"));
    assert!(warp_ts.ends_with("\nexport default completionSpec;\n"));

    // Hidden items must be excluded.
    assert!(!warp_ts.contains("internal-debug"));
    assert!(!warp_ts.contains("internal_debug"));
    assert!(!warp_ts.contains("internal-maintenance"));
    assert!(!warp_ts.contains("internal_arg"));

    let inshellisense_ts = render(spec, IdeTarget::Inshellisense);
    assert!(
        inshellisense_ts.starts_with("/// <reference types=\"@withfig/autocomplete-types\" />\n")
    );
    assert!(inshellisense_ts.contains("Microsoft Inshellisense / withfig/autocomplete Fig.Spec"));
    assert!(inshellisense_ts.contains("export default completionSpec;"));

    let custom_fig = render_fig_spec(
        spec,
        FigOptions::for_dialect(FigDialect::Fig)
            .with_header(HeaderComment::Omit)
            .with_export(ModuleExport::ConstOnly),
    );
    assert!(custom_fig.starts_with("const completionSpec: Fig.Spec = {"));
    assert!(!custom_fig.contains("export default completionSpec;"));
    assert!(!custom_fig.contains("Auto-generated"));
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` JSON parsing with assertion macros"
)]
fn renders_valid_inshellisense_json_matching_typed_value() -> Result<(), Box<dyn std::error::Error>>
{
    let spec = AcmeCli::spec();
    let json_text = render(spec, IdeTarget::InshellisenseJson);
    let parsed: Value = serde_json::from_str(&json_text)?;
    let direct = render_fig_json_value(spec);
    assert_eq!(parsed, direct);

    assert_eq!(parsed["name"], "acme");

    // Global root flags
    let verbose = find_by_name(&parsed["options"], "--verbose").ok_or("missing --verbose")?;
    assert_eq!(verbose["isPersistent"], true);
    assert_eq!(verbose["isRepeatable"], true);

    let config = find_by_name(&parsed["options"], "--config").ok_or("missing --config")?;
    assert_eq!(config["isPersistent"], true);
    assert_eq!(config["args"]["template"], "filepaths");

    // Hidden root flag excluded
    assert!(find_by_name(&parsed["options"], "--internal-debug").is_none());

    // Hidden subcommand excluded
    assert!(find_by_name(&parsed["subcommands"], "internal-maintenance").is_none());

    // `check` subcommand
    let check = find_by_name(&parsed["subcommands"], "check").ok_or("missing check")?;
    assert_eq!(check["name"], json!(["check", "c", "chk"]));

    let format = find_by_name(&check["options"], "--format").ok_or("missing --format")?;
    assert_eq!(
        format["args"]["suggestions"],
        json!(["json", "yaml", "text"])
    );

    let quiet = find_by_name(&check["options"], "--quiet").ok_or("missing --quiet")?;
    assert_eq!(quiet["exclusiveOn"], json!(["--timings"]));

    let timings = find_by_name(&check["options"], "--timings").ok_or("missing --timings")?;
    assert_eq!(timings["dependsOn"], json!(["--output"]));

    let tag = find_by_name(&check["options"], "--tag").ok_or("missing --tag")?;
    assert_eq!(tag["isRepeatable"], true);

    let color = find_by_name(&check["options"], "--color").ok_or("missing --color")?;
    assert_eq!(color["args"]["isOptional"], true);

    let port = find_by_name(&check["options"], "-p").ok_or("missing -p")?;
    assert_eq!(port["name"], "-p");

    let args = check["args"]
        .as_array()
        .ok_or("check args should be array")?;
    assert_eq!(args.len(), 2);
    assert_eq!(args[0]["name"], "WORKSPACE");
    assert_eq!(args[0]["template"], "folders");
    assert_eq!(args[1]["name"], "FILES");
    assert_eq!(args[1]["template"], "filepaths");
    assert_eq!(args[1]["isVariadic"], true);

    // `deploy` subcommand
    let deploy = find_by_name(&parsed["subcommands"], "deploy").ok_or("missing deploy")?;
    assert_eq!(
        deploy["args"]["name"], "ARTIFACT",
        "hidden internal_arg must be filtered out leaving single arg object"
    );
    let env_flag = find_by_name(&deploy["options"], "--env").ok_or("missing --env")?;
    assert_eq!(env_flag["isRequired"], true);
    assert_eq!(env_flag["requiresSeparator"], true);
    assert_eq!(
        env_flag["args"]["suggestions"],
        json!(["dev", "staging", "prod"])
    );

    // Nested `cache -> clear` destructive subcommand & destructive flag
    let cache = find_by_name(&parsed["subcommands"], "cache").ok_or("missing cache")?;
    let clear = find_by_name(&cache["subcommands"], "clear").ok_or("missing cache clear")?;
    assert_eq!(clear["name"], json!(["clear", "rm"]));
    assert_eq!(clear["isDangerous"], true);
    let force = find_by_name(&clear["options"], "--force").ok_or("missing --force")?;
    assert_eq!(force["isDangerous"], true);

    let stats = find_by_name(&cache["subcommands"], "stats").ok_or("missing cache stats")?;
    assert_eq!(stats["isDangerous"], Value::Null);
    Ok(())
}

#[test]
fn renders_carapace_yaml_spec() {
    let spec = AcmeCli::spec();
    let yaml = render_carapace_spec(spec);
    assert_eq!(yaml, render(spec, IdeTarget::Carapace));

    assert!(
        yaml.starts_with(
            "# yaml-language-server: $schema=https://carapace.sh/schemas/command.json\n"
        )
    );
    assert!(yaml.contains("name: \"acme\"\n"));
    assert!(yaml.contains("persistentflags:\n"));
    assert!(yaml.contains("\"-v, --verbose*\":"));
    assert!(yaml.contains("\"-c, --config=\":"));
    assert!(yaml.contains("config: [\"$files\"]"));

    // Subcommand aliases, modifiers, completions, positional & positionalany
    assert!(yaml.contains("aliases: [\"c\", \"chk\"]"));
    assert!(yaml.contains("exclusiveflags:\n      - [\"quiet\", \"timings\"]\n"));
    assert!(yaml.contains("\"-t, --tag=*\":"));
    assert!(yaml.contains("\"--color?\":"));
    assert!(yaml.contains("\"-p=\":"));
    assert!(yaml.contains("\"-e, --env=!\":"));
    assert!(yaml.contains("format: [\"json\", \"yaml\", \"text\"]"));
    assert!(yaml.contains("env: [\"dev\", \"staging\", \"prod\"]"));
    assert!(yaml.contains("hook: [\"$executables\"]"));
    assert!(yaml.contains("positional:\n"));
    assert!(yaml.contains("- [\"$directories\"]"));
    assert!(yaml.contains("positionalany: [\"$files\"]"));

    // Nested subcommands
    assert!(yaml.contains("- name: \"cache\""));
    assert!(yaml.contains("- name: \"clear\""));
    assert!(yaml.contains("aliases: [\"rm\"]"));

    // Hidden items excluded
    assert!(!yaml.contains("internal-debug"));
    assert!(!yaml.contains("internal-maintenance"));
    assert!(!yaml.contains("internal_arg"));
}

#[test]
fn renders_nushell_typed_externs() {
    let spec = AcmeCli::spec();
    let nu = render_nushell_externs(spec);
    assert_eq!(nu, render(spec, IdeTarget::Nushell));

    // Custom choice completers
    assert!(
        nu.contains(
            "def \"nu-complete acme check format\" [] {\n  [\"json\" \"yaml\" \"text\"]\n}"
        )
    );
    assert!(
        nu.contains(
            "def \"nu-complete acme deploy env\" [] {\n  [\"dev\" \"staging\" \"prod\"]\n}"
        )
    );

    // Root and nested externs
    assert!(nu.contains("export extern \"acme\" ["));
    assert!(nu.contains("export extern \"acme check\" ["));
    assert!(nu.contains("export extern \"acme deploy\" ["));
    assert!(nu.contains("export extern \"acme cache clear\" ["));
    assert!(nu.contains("export extern \"acme cache stats\" ["));

    // Flags, short-only flag, typed args, and inherited globals on subcommands
    assert!(nu.contains("  --format(-f): string@\"nu-complete acme check format\""));
    assert!(nu.contains("  --env(-e): string@\"nu-complete acme deploy env\""));
    assert!(nu.contains("  -p: string"));
    assert!(nu.contains("  workspace: directory"));
    assert!(nu.contains("  ...files: path"));
    assert!(nu.contains("  dir?: directory"));

    // Global `--config` propagated into leaf subcommand `acme cache stats`
    let stats_idx = nu.find("export extern \"acme cache stats\" [");
    assert!(stats_idx.is_some());
    if let Some(idx) = stats_idx {
        let stats_block = &nu[idx..];
        assert!(stats_block.contains("  --verbose(-v)"));
        assert!(stats_block.contains("  --config(-c): path"));
    }

    // Hidden items excluded
    assert!(!nu.contains("internal-debug"));
    assert!(!nu.contains("internal-maintenance"));
    assert!(!nu.contains("internal_arg"));
}

#[test]
fn renders_warp_workflows_for_nested_and_root_only_clis() {
    let workflows = workflows_from_spec(AcmeCli::spec());
    let names: Vec<&str> = workflows.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "acme check",
            "acme deploy",
            "acme cache clear",
            "acme cache stats"
        ]
    );

    let deploy = workflows.iter().find(|w| w.name == "acme deploy");
    assert!(deploy.is_some());
    if let Some(deploy) = deploy {
        assert_eq!(deploy.command, "acme deploy --env {{env}} {{artifact}}");
        assert_eq!(deploy.tags, vec!["acme", "deploy"]);
        assert_eq!(deploy.arguments.len(), 2);
        assert_eq!(deploy.arguments[0].name, "env");
        assert_eq!(deploy.arguments[0].default_value.as_deref(), Some("dev"));
        assert_eq!(deploy.arguments[1].name, "artifact");
    }

    let yaml = render(AcmeCli::spec(), IdeTarget::WarpWorkflows);
    assert_eq!(yaml, render_warp_workflows_yaml(&workflows));
    assert!(yaml.contains("---\nname: \"acme deploy\"\n"));
    assert!(yaml.contains("command: \"acme deploy --env {{env}} {{artifact}}\"\n"));
    assert!(yaml.contains("default_value: \"dev\"\n"));

    // Root-only CLI fallback produces one workflow
    let solo = workflows_from_spec(SoloCli::spec());
    assert_eq!(solo.len(), 1);
    assert_eq!(solo[0].name, "solo");
    assert_eq!(solo[0].command, "solo {{input}}");

    // Manual WarpWorkflow YAML rendering
    let custom = render_warp_workflows_yaml(&[WarpWorkflow {
        name: "Custom task".to_owned(),
        command: "tool run {{target}}".to_owned(),
        description: "Run \"custom\"\ntask".to_owned(),
        tags: vec!["tool".to_owned()],
        arguments: vec![WarpWorkflowArg {
            name: "target".to_owned(),
            description: "Build target".to_owned(),
            default_value: Some("release".to_owned()),
        }],
    }]);
    assert!(custom.contains("description: \"Run \\\"custom\\\"\\ntask\""));
    assert!(custom.contains("default_value: \"release\""));
}

#[cfg(feature = "kdl")]
#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` KDL/JSON parsing with assertion macros"
)]
fn kdl_round_trip_matches_compiled_spec_across_all_targets()
-> Result<(), Box<dyn std::error::Error>> {
    let kdl = AcmeCli::to_kdl();

    for &target in IdeTarget::ALL {
        let rendered = usage_ide_completions::render_from_kdl(&kdl, target)?;
        assert!(
            !rendered.trim().is_empty(),
            "rendered output for target {target} should not be empty"
        );
    }

    let from_kdl_json: Value = serde_json::from_str(&usage_ide_completions::render_from_kdl(
        &kdl,
        IdeTarget::InshellisenseJson,
    )?)?;
    assert_eq!(from_kdl_json["name"], "acme");

    let config = find_by_name(&from_kdl_json["options"], "--config").ok_or("missing --config")?;
    assert_eq!(config["isPersistent"], true);
    assert_eq!(
        config["args"]["template"], "filepaths",
        "KDL completer lookup must preserve ValueHint::FilePath"
    );

    let check = find_by_name(&from_kdl_json["subcommands"], "check").ok_or("missing check")?;
    let args = check["args"].as_array().ok_or("check args array")?;
    assert_eq!(
        args[0]["template"], "folders",
        "KDL completer lookup must preserve ValueHint::DirPath"
    );
    assert_eq!(args[1]["template"], "filepaths");
    assert_eq!(args[1]["isVariadic"], true);

    let deploy = find_by_name(&from_kdl_json["subcommands"], "deploy").ok_or("missing deploy")?;
    let env_flag = find_by_name(&deploy["options"], "--env").ok_or("missing --env")?;
    assert_eq!(env_flag["isRequired"], true);
    assert_eq!(env_flag["requiresSeparator"], true);
    assert_eq!(
        env_flag["args"]["suggestions"],
        json!(["dev", "staging", "prod"])
    );

    let cache = find_by_name(&from_kdl_json["subcommands"], "cache").ok_or("missing cache")?;
    let clear = find_by_name(&cache["subcommands"], "clear").ok_or("missing clear")?;
    assert_eq!(clear["isDangerous"], true);

    // Invalid KDL returns InvalidKdl with an underlying error source.
    let err = usage_ide_completions::render_from_kdl("cmd { unclosed", IdeTarget::Warp);
    assert!(matches!(err, Err(UsageIdeCompletionsError::InvalidKdl(_))));
    if let Err(e) = err {
        assert!(std::error::Error::source(&e).is_some());
    }

    // Explicit exclusiveOn / Carapace exclusiveflags from KDL
    let conflict_kdl = r#"
name "demo"
bin "demo"
flag "-v --verbose" help="Verbose" conflicts="--quiet"
flag "-q --quiet" help="Quiet" conflicts="--verbose"
"#;
    let conflict_json: Value = serde_json::from_str(&usage_ide_completions::render_from_kdl(
        conflict_kdl,
        IdeTarget::InshellisenseJson,
    )?)?;
    let verbose = find_by_name(&conflict_json["options"], "--verbose").ok_or("missing verbose")?;
    assert_eq!(verbose["exclusiveOn"], json!(["--quiet"]));

    let conflict_carapace =
        usage_ide_completions::render_from_kdl(conflict_kdl, IdeTarget::Carapace)?;
    assert!(conflict_carapace.contains("exclusiveflags:\n  - [\"quiet\", \"verbose\"]\n"));
    Ok(())
}

#[cfg(feature = "cli")]
#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` subprocess/file I/O setup with assertion macros"
)]
fn cli_binary_renders_from_stdin_and_file_to_stdout_and_out_file()
-> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let bin = env!("CARGO_BIN_EXE_usage-ide-completions");

    // --help, --version, --list-targets
    let help = Command::new(bin).arg("--help").output()?;
    assert!(help.status.success());
    let help_text = String::from_utf8(help.stdout)?;
    assert!(help_text.contains("withfig/autocomplete"));
    assert!(help_text.contains("inshellisense-json"));

    let version = Command::new(bin).arg("--version").output()?;
    assert!(version.status.success());
    assert!(String::from_utf8(version.stdout)?.contains("usage-ide-completions 0.1.0"));

    let list = Command::new(bin).arg("--list-targets").output()?;
    assert!(list.status.success());
    let list_text = String::from_utf8(list.stdout)?;
    assert!(list_text.lines().any(|l| l == "warp"));
    assert!(list_text.lines().any(|l| l == "inshellisense"));
    assert!(list_text.lines().any(|l| l == "carapace"));
    assert!(list_text.lines().any(|l| l == "nushell"));
    assert!(list_text.lines().any(|l| l == "warp-workflows"));

    // stdin -> stdout JSON
    let kdl = AcmeCli::to_kdl();
    let mut child = Command::new(bin)
        .args(["--target", "inshellisense-json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(kdl.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    assert!(
        output.status.success(),
        "cli stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(parsed["name"], "acme");

    // input file -> -o output file
    let tmp_dir = tempfile::tempdir()?;
    let in_file = tmp_dir.path().join("acme.usage.kdl");
    let out_file = tmp_dir.path().join("nested").join("acme.yaml");
    std::fs::write(&in_file, &kdl)?;

    let status = Command::new(bin)
        .arg("--target")
        .arg("carapace")
        .arg(&in_file)
        .arg("-o")
        .arg(&out_file)
        .status()?;
    assert!(status.success());
    let written = std::fs::read_to_string(&out_file)?;
    assert!(written.contains("name: \"acme\""));
    assert!(written.contains("persistentflags:"));

    // Unknown target exits non-zero
    let bad = Command::new(bin)
        .args(["--target", "nonexistent"])
        .output()?;
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unknown IDE completion target"));
    Ok(())
}
