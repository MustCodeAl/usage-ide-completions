//! Integration tests covering every IDE-style completion target, options, edge cases,
//! Usage KDL round-trips (`kdl` feature), and the standalone binary (`cli` feature).

use std::ffi::OsStr;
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

fn require_by_name<'a>(items: &'a Value, expected: &str) -> &'a Value {
    let found = find_by_name(items, expected);
    assert!(
        found.is_some(),
        "expected entry named `{expected}` in {items}"
    );
    found.expect("verified Some above")
}

fn os_args<'a>(raw: &'a [&'a str]) -> Vec<&'a OsStr> {
    raw.iter().map(OsStr::new).collect()
}

#[test]
fn cli_fixtures_parse_check_and_solo() {
    let parsed_check = AcmeCli::try_parse_from(&os_args(&[
        "acme",
        "-vv",
        "--config",
        "cfg.toml",
        "--internal-debug",
        "check",
        "--format",
        "yaml",
        "--output",
        "out.txt",
        "--timings",
        "-t",
        "lint",
        "--color=auto",
        "-p",
        "8080",
        "ws",
        "a.rs",
    ]))
    .expect("valid check invocation should parse");
    assert_eq!(parsed_check.verbose, 2, "counted verbose flag");
    assert_eq!(
        parsed_check.config,
        Some(PathBuf::from("cfg.toml")),
        "global config path"
    );
    assert!(parsed_check.internal_debug, "hidden flag parses");
    assert!(
        matches!(
            parsed_check.cmd,
            AcmeCmd::Check {
                format: Some(OutputFormat::Yaml),
                quiet: false,
                output: Some(_),
                timings: true,
                ref tag,
                color: Some(_),
                port: Some(8080),
                ref workspace,
                ref files,
            } if tag == &["lint"] && workspace == &PathBuf::from("ws") && files.len() == 1
        ),
        "parsed Check command fields"
    );

    let solo = SoloCli::try_parse_from(&os_args(&["solo", "data.txt"])).expect("solo CLI parses");
    assert_eq!(
        solo.input,
        PathBuf::from("data.txt"),
        "solo positional input"
    );
}

#[test]
fn cli_fixtures_parse_deploy_and_cache() {
    let parsed_deploy = AcmeCli::try_parse_from(&os_args(&[
        "acme",
        "deploy",
        "--env=prod",
        "--hook",
        "notify",
        "app.tgz",
        "extra",
    ]))
    .expect("valid deploy invocation should parse");
    assert!(
        matches!(
            parsed_deploy.cmd,
            AcmeCmd::Deploy {
                env: TargetEnv::Prod,
                hook: Some(_),
                ref artifact,
                internal_arg: Some(_),
            } if artifact == &PathBuf::from("app.tgz")
        ),
        "parsed Deploy command fields"
    );

    let parsed_clear =
        AcmeCli::try_parse_from(&os_args(&["acme", "cache", "clear", "--force", "tmp"]))
            .expect("valid cache clear invocation should parse");
    assert!(
        matches!(
            parsed_clear.cmd,
            AcmeCmd::Cache {
                action: CacheCmd::Clear {
                    force: true,
                    dir: Some(_)
                }
            }
        ),
        "parsed CacheCmd::Clear fields"
    );

    let parsed_stats = AcmeCli::try_parse_from(&os_args(&["acme", "cache", "stats"]))
        .expect("valid cache stats invocation should parse");
    assert!(
        matches!(
            parsed_stats.cmd,
            AcmeCmd::Cache {
                action: CacheCmd::Stats
            }
        ),
        "parsed CacheCmd::Stats"
    );

    let parsed_maint = AcmeCli::try_parse_from(&os_args(&["acme", "internal-maintenance"]))
        .expect("hidden subcommand still parses");
    assert!(
        matches!(parsed_maint.cmd, AcmeCmd::InternalMaintenance),
        "parsed hidden maintenance variant"
    );
}

#[test]
fn target_parsing_display_and_extensions() {
    assert_eq!(
        IdeTarget::ALL.len(),
        7,
        "expected 7 targets in IdeTarget::ALL"
    );
    assert_eq!(
        IdeTarget::default(),
        IdeTarget::Warp,
        "default target must be Warp"
    );

    let cases = [
        ("warp", IdeTarget::Warp),
        ("WARP-FIG", IdeTarget::Warp),
        ("inshellisense", IdeTarget::Inshellisense),
        ("inshellisense-ts", IdeTarget::Inshellisense),
        ("inshellisense-json", IdeTarget::InshellisenseJson),
        ("fig-json", IdeTarget::InshellisenseJson),
        ("json", IdeTarget::InshellisenseJson),
        ("carapace", IdeTarget::Carapace),
        ("carapace-yaml", IdeTarget::Carapace),
        ("nu", IdeTarget::Nushell),
        ("nushell", IdeTarget::Nushell),
        ("warp-workflows", IdeTarget::WarpWorkflows),
        ("warp-yaml", IdeTarget::WarpWorkflows),
        ("workflows", IdeTarget::WarpWorkflows),
        ("fig", IdeTarget::Fig),
        ("withfig", IdeTarget::Fig),
    ];
    for (raw, expected) in cases {
        assert_eq!(
            IdeTarget::parse(raw).ok(),
            Some(expected),
            "target alias `{raw}` should parse to {expected:?}"
        );
    }

    for &target in IdeTarget::ALL {
        let roundtrip: Result<IdeTarget, _> = target.to_string().parse();
        assert_eq!(
            roundtrip.ok(),
            Some(target),
            "Display/FromStr roundtrip failed for {target:?}"
        );
    }

    assert_eq!(IdeTarget::Warp.file_extension(), "ts", "warp extension");
    assert_eq!(
        IdeTarget::Inshellisense.file_extension(),
        "ts",
        "inshellisense extension"
    );
    assert_eq!(IdeTarget::Fig.file_extension(), "ts", "fig extension");
    assert_eq!(
        IdeTarget::InshellisenseJson.file_extension(),
        "json",
        "json extension"
    );
    assert_eq!(
        IdeTarget::Carapace.file_extension(),
        "yaml",
        "carapace extension"
    );
    assert_eq!(
        IdeTarget::WarpWorkflows.file_extension(),
        "yaml",
        "warp-workflows extension"
    );
    assert_eq!(
        IdeTarget::Nushell.file_extension(),
        "nu",
        "nushell extension"
    );

    let err = IdeTarget::parse("bogus");
    assert!(
        matches!(
            err,
            Err(UsageIdeCompletionsError::UnknownTarget(ref s)) if s == "bogus"
        ),
        "unknown target should return UnknownTarget(\"bogus\")"
    );
}

#[test]
fn renders_warp_inshellisense_and_fig_typescript_specs() {
    let spec = AcmeCli::spec();
    let warp_ts = render(spec, IdeTarget::Warp);

    assert!(
        warp_ts.starts_with(
            "// Auto-generated by usage-ide-completions (Warp Terminal / withfig/autocomplete Fig.Spec)."
        ),
        "warp TS should start with Warp header comment"
    );
    for needle in [
        "const completionSpec: Fig.Spec = {",
        "name: \"acme\",",
        "description: \"Manage \\\"workspace\\\" builds\\nwith safe escaping \\\\ and hints\",",
        "name: [\"check\", \"c\", \"chk\"]",
        "isPersistent: true,",
        "isRepeatable: true,",
        "isRequired: true,",
        "isDangerous: true,",
        "requiresSeparator: true,",
        "exclusiveOn: [\"--timings\"],",
        "dependsOn: [\"--output\"],",
        "suggestions: [\"json\", \"yaml\", \"text\"],",
        "suggestions: [\"dev\", \"staging\", \"prod\"],",
        "template: \"folders\",",
        "template: \"filepaths\",",
        "isOptional: true,",
        "isVariadic: true,",
    ] {
        assert!(warp_ts.contains(needle), "warp TS missing `{needle}`");
    }
    assert!(
        warp_ts.ends_with("\nexport default completionSpec;\n"),
        "warp TS must end with default export"
    );
    for hidden in [
        "internal-debug",
        "internal_debug",
        "internal-maintenance",
        "internal_arg",
    ] {
        assert!(
            !warp_ts.contains(hidden),
            "hidden item `{hidden}` leaked into warp TS"
        );
    }

    let inshellisense_ts = render(spec, IdeTarget::Inshellisense);
    assert!(
        inshellisense_ts.starts_with("/// <reference types=\"@withfig/autocomplete-types\" />\n"),
        "inshellisense TS must begin with type reference"
    );
    assert!(
        inshellisense_ts.contains("Microsoft Inshellisense / withfig/autocomplete Fig.Spec"),
        "inshellisense TS header missing dialect name"
    );

    let custom_fig = render_fig_spec(
        spec,
        FigOptions::for_dialect(FigDialect::Fig)
            .with_header(HeaderComment::Omit)
            .with_export(ModuleExport::ConstOnly),
    );
    assert!(
        custom_fig.starts_with("const completionSpec: Fig.Spec = {"),
        "Omit header option should start directly with completionSpec"
    );
    assert!(
        !custom_fig.contains("export default completionSpec;"),
        "ConstOnly option must omit default export"
    );
    assert!(
        !custom_fig.contains("Auto-generated"),
        "Omit header option must omit header comment"
    );
}

#[test]
fn renders_valid_inshellisense_json_matching_typed_value() {
    let spec = AcmeCli::spec();
    let json_text = render(spec, IdeTarget::InshellisenseJson);
    let parsed: Value = serde_json::from_str(&json_text).expect("valid JSON output");
    assert_eq!(
        parsed,
        render_fig_json_value(spec),
        "rendered JSON string must match render_fig_json_value"
    );
    assert_eq!(parsed["name"], "acme", "root name");

    let verbose = require_by_name(&parsed["options"], "--verbose");
    assert_eq!(verbose["isPersistent"], true, "verbose is persistent");
    assert_eq!(verbose["isRepeatable"], true, "verbose is repeatable");

    let config = require_by_name(&parsed["options"], "--config");
    assert_eq!(config["isPersistent"], true, "config is persistent");
    assert_eq!(config["args"]["template"], "filepaths", "config file hint");

    assert!(
        find_by_name(&parsed["options"], "--internal-debug").is_none(),
        "hidden root flag must be omitted"
    );
    assert!(
        find_by_name(&parsed["subcommands"], "internal-maintenance").is_none(),
        "hidden subcommand must be omitted"
    );

    assert_check_subcommand_json(&parsed);
    assert_deploy_and_cache_json(&parsed);
}

fn assert_check_subcommand_json(parsed: &Value) {
    let check = require_by_name(&parsed["subcommands"], "check");
    assert_eq!(check["name"], json!(["check", "c", "chk"]), "check aliases");

    let format = require_by_name(&check["options"], "--format");
    assert_eq!(
        format["args"]["suggestions"],
        json!(["json", "yaml", "text"]),
        "format choices"
    );
    assert_eq!(
        require_by_name(&check["options"], "--quiet")["exclusiveOn"],
        json!(["--timings"]),
        "quiet exclusiveOn"
    );
    assert_eq!(
        require_by_name(&check["options"], "--timings")["dependsOn"],
        json!(["--output"]),
        "timings dependsOn"
    );
    assert_eq!(
        require_by_name(&check["options"], "--tag")["isRepeatable"],
        true,
        "tag repeatable"
    );
    assert_eq!(
        require_by_name(&check["options"], "--color")["args"]["isOptional"],
        true,
        "color optional value"
    );
    assert_eq!(
        require_by_name(&check["options"], "-p")["name"],
        "-p",
        "short-only port flag"
    );

    let args = check["args"].as_array().expect("check args array");
    assert_eq!(args.len(), 2, "check arg count");
    assert_eq!(args[0]["name"], "WORKSPACE", "first positional name");
    assert_eq!(args[0]["template"], "folders", "first positional hint");
    assert_eq!(args[1]["name"], "FILES", "second positional name");
    assert_eq!(args[1]["template"], "filepaths", "second positional hint");
    assert_eq!(args[1]["isVariadic"], true, "second positional variadic");
}

fn assert_deploy_and_cache_json(parsed: &Value) {
    let deploy = require_by_name(&parsed["subcommands"], "deploy");
    assert_eq!(
        deploy["args"]["name"], "ARTIFACT",
        "hidden internal_arg must be filtered out leaving single arg object"
    );
    let env_flag = require_by_name(&deploy["options"], "--env");
    assert_eq!(env_flag["isRequired"], true, "env required");
    assert_eq!(env_flag["requiresSeparator"], true, "env requiresSeparator");
    assert_eq!(
        env_flag["args"]["suggestions"],
        json!(["dev", "staging", "prod"]),
        "env choices"
    );

    let cache = require_by_name(&parsed["subcommands"], "cache");
    let clear = require_by_name(&cache["subcommands"], "clear");
    assert_eq!(clear["name"], json!(["clear", "rm"]), "clear aliases");
    assert_eq!(clear["isDangerous"], true, "clear destructive effect");
    assert_eq!(
        require_by_name(&clear["options"], "--force")["isDangerous"],
        true,
        "force destructive effect"
    );
    assert_eq!(
        require_by_name(&cache["subcommands"], "stats")["isDangerous"],
        Value::Null,
        "read command should not be dangerous"
    );
}

#[test]
fn renders_carapace_yaml_spec() {
    let spec = AcmeCli::spec();
    let yaml = render_carapace_spec(spec);
    assert_eq!(
        yaml,
        render(spec, IdeTarget::Carapace),
        "render_carapace_spec must match unified render()"
    );
    assert!(
        yaml.starts_with(
            "# yaml-language-server: $schema=https://carapace.sh/schemas/command.json\n"
        ),
        "carapace YAML must start with schema header"
    );

    for needle in [
        "name: \"acme\"\n",
        "persistentflags:\n",
        "\"-v, --verbose*\":",
        "\"-c, --config=\":",
        "config: [\"$files\"]",
        "aliases: [\"c\", \"chk\"]",
        "exclusiveflags:\n      - [\"quiet\", \"timings\"]\n",
        "\"-t, --tag=*\":",
        "\"--color?\":",
        "\"-p=\":",
        "\"-e, --env=!\":",
        "format: [\"json\", \"yaml\", \"text\"]",
        "env: [\"dev\", \"staging\", \"prod\"]",
        "hook: [\"$executables\"]",
        "positional:\n",
        "- [\"$directories\"]",
        "positionalany: [\"$files\"]",
        "- name: \"cache\"",
        "- name: \"clear\"",
        "aliases: [\"rm\"]",
    ] {
        assert!(yaml.contains(needle), "carapace YAML missing `{needle}`");
    }

    for hidden in ["internal-debug", "internal-maintenance", "internal_arg"] {
        assert!(
            !yaml.contains(hidden),
            "hidden item `{hidden}` leaked into carapace YAML"
        );
    }
}

#[test]
fn renders_nushell_typed_externs() {
    let spec = AcmeCli::spec();
    let nu = render_nushell_externs(spec);
    assert_eq!(
        nu,
        render(spec, IdeTarget::Nushell),
        "render_nushell_externs must match unified render()"
    );

    for needle in [
        "def \"nu-complete acme check format\" [] {\n  [\"json\" \"yaml\" \"text\"]\n}",
        "def \"nu-complete acme deploy env\" [] {\n  [\"dev\" \"staging\" \"prod\"]\n}",
        "export extern \"acme\" [",
        "export extern \"acme check\" [",
        "export extern \"acme deploy\" [",
        "export extern \"acme cache clear\" [",
        "export extern \"acme cache stats\" [",
        "  --format(-f): string@\"nu-complete acme check format\"",
        "  --env(-e): string@\"nu-complete acme deploy env\"",
        "  -p: string",
        "  workspace: directory",
        "  ...files: path",
        "  dir?: directory",
    ] {
        assert!(nu.contains(needle), "nushell output missing `{needle}`");
    }

    let stats_idx = nu
        .find("export extern \"acme cache stats\" [")
        .expect("acme cache stats extern block");
    let stats_block = &nu[stats_idx..];
    assert!(
        stats_block.contains("  --verbose(-v)"),
        "nested subcommand must inherit global --verbose"
    );
    assert!(
        stats_block.contains("  --config(-c): path"),
        "nested subcommand must inherit global --config"
    );

    for hidden in ["internal-debug", "internal-maintenance", "internal_arg"] {
        assert!(
            !nu.contains(hidden),
            "hidden item `{hidden}` leaked into nushell output"
        );
    }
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
        ],
        "leaf workflow names should cover all visible leaf subcommands"
    );

    let deploy = workflows
        .iter()
        .find(|w| w.name == "acme deploy")
        .expect("acme deploy workflow");
    assert_eq!(
        deploy.command, "acme deploy --env {{env}} {{artifact}}",
        "deploy workflow command template"
    );
    assert_eq!(deploy.tags, vec!["acme", "deploy"], "deploy workflow tags");
    assert_eq!(deploy.arguments.len(), 2, "deploy workflow arg count");
    assert_eq!(deploy.arguments[0].name, "env", "first arg name");
    assert_eq!(
        deploy.arguments[0].default_value.as_deref(),
        Some("dev"),
        "first choice becomes default_value"
    );
    assert_eq!(deploy.arguments[1].name, "artifact", "second arg name");

    let yaml = render(AcmeCli::spec(), IdeTarget::WarpWorkflows);
    assert_eq!(
        yaml,
        render_warp_workflows_yaml(&workflows),
        "unified render must match render_warp_workflows_yaml"
    );
    assert!(
        yaml.contains("---\nname: \"acme deploy\"\n"),
        "workflow doc header"
    );
    assert!(
        yaml.contains("command: \"acme deploy --env {{env}} {{artifact}}\"\n"),
        "workflow command line"
    );
    assert!(
        yaml.contains("default_value: \"dev\"\n"),
        "workflow default_value"
    );

    let solo = workflows_from_spec(SoloCli::spec());
    assert_eq!(solo.len(), 1, "root-only CLI produces one workflow");
    assert_eq!(solo[0].name, "solo", "root-only workflow name");
    assert_eq!(
        solo[0].command, "solo {{input}}",
        "root-only workflow command"
    );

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
    assert!(
        custom.contains("description: \"Run \\\"custom\\\"\\ntask\""),
        "custom workflow YAML escaping"
    );
    assert!(
        custom.contains("default_value: \"release\""),
        "custom default_value"
    );
}

#[cfg(feature = "kdl")]
#[test]
fn kdl_round_trip_matches_compiled_spec_across_all_targets() {
    let kdl = AcmeCli::to_kdl();

    for &target in IdeTarget::ALL {
        let rendered = usage_ide_completions::render_from_kdl(&kdl, target)
            .expect("KDL rendering should succeed for all targets");
        assert!(
            !rendered.trim().is_empty(),
            "rendered output for target {target} should not be empty"
        );
    }

    let from_kdl_json: Value = serde_json::from_str(
        &usage_ide_completions::render_from_kdl(&kdl, IdeTarget::InshellisenseJson)
            .expect("KDL to JSON"),
    )
    .expect("valid JSON from KDL");
    assert_eq!(from_kdl_json["name"], "acme", "KDL root name");

    let config = require_by_name(&from_kdl_json["options"], "--config");
    assert_eq!(config["isPersistent"], true, "KDL persistent flag");
    assert_eq!(
        config["args"]["template"], "filepaths",
        "KDL completer lookup must preserve ValueHint::FilePath"
    );

    let check = require_by_name(&from_kdl_json["subcommands"], "check");
    let args = check["args"].as_array().expect("check args array");
    assert_eq!(
        args[0]["template"], "folders",
        "KDL completer lookup must preserve ValueHint::DirPath"
    );
    assert_eq!(args[1]["template"], "filepaths", "KDL second arg hint");
    assert_eq!(args[1]["isVariadic"], true, "KDL variadic arg");

    let deploy = require_by_name(&from_kdl_json["subcommands"], "deploy");
    let env_flag = require_by_name(&deploy["options"], "--env");
    assert_eq!(env_flag["isRequired"], true, "KDL required flag");
    assert_eq!(env_flag["requiresSeparator"], true, "KDL require_equals");
    assert_eq!(
        env_flag["args"]["suggestions"],
        json!(["dev", "staging", "prod"]),
        "KDL flag choices"
    );

    let cache = require_by_name(&from_kdl_json["subcommands"], "cache");
    let clear = require_by_name(&cache["subcommands"], "clear");
    assert_eq!(clear["isDangerous"], true, "KDL destructive effect");

    let err = usage_ide_completions::render_from_kdl("cmd { unclosed", IdeTarget::Warp)
        .expect_err("malformed KDL must fail");
    assert!(
        matches!(err, UsageIdeCompletionsError::InvalidKdl(_)),
        "malformed KDL must return InvalidKdl"
    );
    assert!(
        std::error::Error::source(&err).is_some(),
        "InvalidKdl must expose underlying error source"
    );

    let conflict_kdl = r#"
name "demo"
bin "demo"
flag "-v --verbose" help="Verbose" conflicts="--quiet"
flag "-q --quiet" help="Quiet" conflicts="--verbose"
"#;
    let conflict_json: Value = serde_json::from_str(
        &usage_ide_completions::render_from_kdl(conflict_kdl, IdeTarget::InshellisenseJson)
            .expect("conflict KDL to JSON"),
    )
    .expect("valid conflict JSON");
    assert_eq!(
        require_by_name(&conflict_json["options"], "--verbose")["exclusiveOn"],
        json!(["--quiet"]),
        "KDL conflicts map to Fig exclusiveOn"
    );

    let conflict_carapace =
        usage_ide_completions::render_from_kdl(conflict_kdl, IdeTarget::Carapace)
            .expect("conflict KDL to Carapace");
    assert!(
        conflict_carapace.contains("exclusiveflags:\n  - [\"quiet\", \"verbose\"]\n"),
        "KDL conflicts map to sorted Carapace exclusiveflags"
    );
}

#[cfg(feature = "cli")]
#[test]
fn cli_binary_renders_from_stdin_and_file_to_stdout_and_out_file() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let bin = env!("CARGO_BIN_EXE_usage-ide-completions");

    let help = Command::new(bin)
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(help.status.success(), "--help must succeed");
    let help_text = String::from_utf8(help.stdout).expect("utf8 --help");
    assert!(
        help_text.contains("withfig/autocomplete"),
        "--help mentions withfig"
    );
    assert!(
        help_text.contains("inshellisense-json"),
        "--help mentions inshellisense-json"
    );

    let version = Command::new(bin)
        .arg("--version")
        .output()
        .expect("run --version");
    assert!(version.status.success(), "--version must succeed");
    assert!(
        String::from_utf8(version.stdout)
            .expect("utf8 --version")
            .contains(concat!("usage-ide-completions ", env!("CARGO_PKG_VERSION"))),
        "--version must print current package version"
    );

    let list = Command::new(bin)
        .arg("--list-targets")
        .output()
        .expect("run --list-targets");
    assert!(list.status.success(), "--list-targets must succeed");
    let list_text = String::from_utf8(list.stdout).expect("utf8 --list-targets");
    for expected in [
        "warp",
        "inshellisense",
        "carapace",
        "nushell",
        "warp-workflows",
    ] {
        assert!(
            list_text.lines().any(|line| line == expected),
            "--list-targets missing `{expected}`"
        );
    }

    let kdl = AcmeCli::to_kdl();
    let mut child = Command::new(bin)
        .args(["--target", "inshellisense-json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn binary for stdin test");
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(kdl.as_bytes()).expect("write KDL to stdin");
    }
    let output = child.wait_with_output().expect("wait for stdin child");
    assert!(
        output.status.success(),
        "cli stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).expect("valid JSON on stdout");
    assert_eq!(parsed["name"], "acme", "stdin JSON root name");

    let tmp_dir = tempfile::tempdir().expect("create temp dir");
    let in_file = tmp_dir.path().join("acme.usage.kdl");
    let out_file = tmp_dir.path().join("nested").join("acme.yaml");
    std::fs::write(&in_file, &kdl).expect("write temp KDL file");

    let status = Command::new(bin)
        .args(["--target=carapace", "-o"])
        .arg(&out_file)
        .arg(&in_file)
        .status()
        .expect("run binary with file input and -o output");
    assert!(status.success(), "file-to-file render must succeed");
    let written = std::fs::read_to_string(&out_file).expect("read rendered file");
    assert!(written.contains("name: \"acme\""), "output file root name");
    assert!(
        written.contains("persistentflags:"),
        "output file persistentflags"
    );

    let bad = Command::new(bin)
        .args(["--target", "nonexistent"])
        .output()
        .expect("run binary with invalid target");
    assert!(!bad.status.success(), "unknown target must exit non-zero");
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("unknown IDE completion target"),
        "unknown target stderr message"
    );
}
