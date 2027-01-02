# usage-ide-completions

Generate IDE-style terminal completion specs, `.usage.kdl` specs, and Warp Workflows directly from compiled [`usage-rs`](https://usage.jdx.dev) CLIs, `.usage.kdl` files, installed `usage`-powered binaries, `#USAGE` scripts, or any CLI's `--help` output. The CLI binary also acts as a transparent drop-in wrapper around `usage`.

`usage-ide-completions` targets modern interactive completion menus and shells from one source of truth:

| Target (`IdeTarget`) | CLI `--target` | Extension | Standard `--install` path | Format & consumer |
|---|---|---|---|---|
| `IdeTarget::Warp` | `warp` | `.ts` | `~/.fig/autocomplete/src/<bin>.ts` | Warp Terminal (`withfig/autocomplete` `Fig.Spec` TypeScript) |
| `IdeTarget::Inshellisense` | `inshellisense` | `.ts` | `~/.inshellisense/specs/<bin>.ts` | Microsoft Inshellisense (`withfig/autocomplete` `Fig.Spec` TypeScript with `@withfig/autocomplete-types`) |
| `IdeTarget::InshellisenseJson` | `inshellisense-json` | `.json` | `~/.inshellisense/specs/<bin>.json` | Pure JSON `withfig/autocomplete` (`Fig.Spec`) object for Inshellisense and runtime tooling |
| `IdeTarget::Carapace` | `carapace` | `.yaml` | `$XDG_CONFIG_HOME/carapace/specs/<bin>.yaml` | Carapace (`carapace-spec`) YAML powering Bash, Zsh, Fish, Nushell, PowerShell, Elvish, Oil, Xonsh, and Cmd |
| `IdeTarget::Nushell` | `nushell` | `.nu` | `$XDG_CONFIG_HOME/nushell/completions/<bin>.nu` | Typed Nushell `export extern` definitions with custom choice completers |
| `IdeTarget::WarpWorkflows` | `warp-workflows` | `.yaml` | `~/.warp/workflows/<bin>.yaml` | Parameterized Warp Terminal Workflows (`~/.warp/workflows/<bin>.yaml`) |
| `IdeTarget::Fig` | `fig` | `.ts` | `~/.fig/autocomplete/src/<bin>.ts` | Generic open-source `withfig/autocomplete` (`Fig.Spec`) TypeScript module |

When `XDG_CONFIG_HOME` is unset or empty, `carapace` and `nushell` install under `~/.config`.

The TypeScript completion format emitted by `warp`, `inshellisense`, and `fig` is the open-source MIT [`withfig/autocomplete`](https://github.com/withfig/autocomplete) (`Fig.Spec`) schema. Fig is no longer a standalone terminal after its acquisition by AWS (Amazon CodeWhisperer for Command Line, Amazon Q Developer CLI, and Kiro CLI), while the open-source `Fig.Spec` format remains the shared spec schema consumed by Warp Terminal, Microsoft Inshellisense, and community completion runtimes.

## Installation

Add `usage-ide-completions` to `Cargo.toml`:

```toml
[dependencies]
usage-rs = "8.0"
usage-ide-completions = "0.3"
```

To parse `.usage.kdl` files directly via `usage-lib`, enable the `kdl` feature:

```toml
[dependencies]
usage-ide-completions = { version = "0.3", features = ["kdl"] }
```

To build the standalone CLI binary (`usage-ide-completions`), enable the `cli` feature (which implies `kdl`):

```bash
cargo install usage-ide-completions --features cli
```

Requires Rust `1.100` or newer (Edition 2024).

## Library usage

Pass `YourCli::spec()` from any `#[derive(usage_rs::Cli)]` struct to `render` or a target-specific renderer:

```rust
use usage_ide_completions::{
    FigDialect, FigOptions, HeaderComment, IdeTarget, ModuleExport, render,
    render_carapace_spec, render_fig_json_value, render_fig_spec,
    render_nushell_externs, render_warp_workflows_yaml, workflows_from_spec,
};
use usage_rs::{Cli, Subcommands, ValueEnum};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Format {
    Json,
    Yaml,
    Text,
}

#[derive(Debug, Cli)]
#[usage(bin = "acme", about = "Manage workspace tasks")]
struct AcmeCli {
    /// Increase log verbosity.
    #[usage(short, long, global)]
    verbose: bool,

    #[usage(subcommand)]
    cmd: AcmeCmd,
}

#[derive(Debug, Subcommands)]
enum AcmeCmd {
    /// Run checks on a target directory.
    #[usage(alias = "c")]
    Check {
        /// Output format.
        #[usage(short, long, value_enum)]
        format: Option<Format>,

        /// Target workspace directory.
        #[usage(value_hint = usage_rs::ValueHint::DirPath)]
        dir: Option<std::path::PathBuf>,
    },
}

let spec = AcmeCli::spec();

// Unified entrypoint for all targets
let warp_ts = render(spec, IdeTarget::Warp);
let inshellisense_ts = render(spec, IdeTarget::Inshellisense);
let inshellisense_json = render(spec, IdeTarget::InshellisenseJson);
let carapace_yaml = render(spec, IdeTarget::Carapace);
let nushell_mod = render(spec, IdeTarget::Nushell);
let warp_workflows = render(spec, IdeTarget::WarpWorkflows);

// Custom withfig/autocomplete TypeScript options (zero raw bool parameters)
let custom_ts = render_fig_spec(
    spec,
    FigOptions {
        dialect: FigDialect::Inshellisense,
        header: HeaderComment::Omit,
        export: ModuleExport::ConstOnly,
    },
);

// Direct typed helpers
let json_value = render_fig_json_value(spec);
let carapace = render_carapace_spec(spec);
let nushell = render_nushell_externs(spec);
let workflows = workflows_from_spec(spec);
let workflows_yaml = render_warp_workflows_yaml(&workflows);
```

### `usage` compatibility, `--help` parsing, app probing, pass-through, and `#USAGE` scripts (`kdl` feature)

With `features = ["kdl"]`, you can:
- Render completions from Usage KDL (with optional binary name override) or execute `--usage-cmd` commands without a shell.
- Probe installed binaries automatically (`discover_app_spec_with_fallback`, `discover_app_spec_with_mode`, `render_from_app_auto`, `SpecDiscoveryMode`, `DiscoveredSpecSource`): tries `usage-rs 8`'s canonical `__usage_spec__` endpoint first, then `usage`, `--usage-spec`, `completions usage`, `completion usage`, and `generate usage`, and automatically falls back to bounded recursive `--help` discovery when the binary exposes no Usage spec.
- Parse `--help` output from `clap`, `cobra`, `click`, `argparse`, `usage`, and GNU-style CLIs statically (`parse_help_text`, `render_from_help`, `render_kdl_from_help`) or recursively with bounded depth, command count, and timeout (`HelpDiscoverOptions`, `discover_from_help`, `render_from_help_app`, `render_kdl_from_help_app`).
- Read `#USAGE` scripts, install completions with foreign-file protection, delegate shell targets (`bash`, `zsh`, `fish`, `nu`, `powershell`, `elvish`) to `usage`, or forward any non-IDE `usage` subcommand transparently with recursion protection (`forward_usage_cli`, `resolve_real_usage_binary`).
- Report structured errors via `jdx_err::Diagnostic` on `UsageIdeCompletionsError` and `KdlParseError` (preserving KDL source spans and actionable help hints).

```rust
use std::path::Path;
use std::time::Duration;
use usage_ide_completions::{
    AppDiscoveryOptions, CompletionSpecSource, CompletionTarget, GenerateCompletionRequest,
    IdeTarget, OverwritePolicy, discover_app_spec, generate_completion, install_completion_in,
    render_from_app, render_from_app_with, render_from_kdl, render_from_kdl_for_bin,
    render_from_script_file, render_from_usage_cmd,
};

let kdl = r#"
cmd "check" help="Run checks" {
    flag "-f --format <format>" help="Output format" {
        arg "<format>" {
            choices "json" "yaml" "text"
        }
    }
}
"#;

let warp_ts = render_from_kdl_for_bin(kdl, Some("acme"), IdeTarget::Warp)?;
let carapace_yaml = render_from_kdl(kdl, IdeTarget::Carapace)?;

// Run a `--usage-cmd` command string directly (quote-aware split, no shell)
let from_cmd = render_from_usage_cmd("mise usage", Some("mise"), IdeTarget::Carapace)?;

// Install with ownership protection (refuses to overwrite foreign files unless Force)
let outcome = install_completion_in(
    IdeTarget::Warp,
    "acme",
    &warp_ts,
    Path::new("/home/user"),
    None,
    OverwritePolicy::PreserveForeign,
)?;

// Unified `usage generate completion` request for IDE targets or delegated `usage` shells
let req = GenerateCompletionRequest::new(
    CompletionTarget::Ide(IdeTarget::Warp),
    "acme",
    CompletionSpecSource::InlineKdl(kdl.to_owned()),
);
let generated = generate_completion(&req)?;

// Auto-probe any installed CLI with automatic `--help` fallback
let auto_spec = usage_ide_completions::discover_app_spec_with_fallback(
    "git",
    &AppDiscoveryOptions::new(),
    &usage_ide_completions::HelpDiscoverOptions::new(),
)?;
let auto_warp = usage_ide_completions::render_from_app_auto("git", IdeTarget::Warp)?;

// Strict native Usage spec probing (`__usage_spec__`, `usage`, `--usage-spec`, ...)
let discovered = discover_app_spec("mise")?;
let mise_warp = render_from_app("mise", IdeTarget::Warp)?;
let options = AppDiscoveryOptions::new()
    .with_spec_args(["spec"])
    .with_timeout(Duration::from_secs(5));
let custom = render_from_app_with("my-tool", IdeTarget::Carapace, &options)?;

// Parse static `--help` text or probe any CLI's `--help` tree directly
let kdl_from_help = usage_ide_completions::render_kdl_from_help("rg", "Usage: rg [OPTIONS] PATTERN\n");
let help_opts = usage_ide_completions::HelpDiscoverOptions::new()
    .with_max_depth(2)
    .with_max_commands(32);
let from_help = usage_ide_completions::render_from_help_app("git", IdeTarget::Warp, &help_opts)?;

// Forward any other `usage` command transparently (guards against recursive self-invocation)
let passthrough = usage_ide_completions::UsagePassthroughOptions::new();
let _exit = usage_ide_completions::forward_usage_cli(["lint", "mycli.usage.kdl"], &passthrough)?;

// Extract embedded `#USAGE` comments directly from a script file
let script_completion = render_from_script_file("./scripts/deploy.sh", IdeTarget::Nushell)?;
# Ok::<(), usage_ide_completions::UsageIdeCompletionsError>(())
```

## CLI usage

With `--features cli`, the `usage-ide-completions` binary offers a drop-in `generate completion` (alias `generate c`) subcommand matching `usage generate completion` alongside direct flags:

```bash
# Zero-flag automatic discovery (probes Usage specs first, falls back to `--help` automatically)
usage-ide-completions generate completion warp git --install
usage-ide-completions generate completion bash rg
usage-ide-completions auto-install warp mise rg fd jq

# Drop-in `usage generate completion` syntax with explicit spec sources
usage-ide-completions generate completion warp mycli --file mycli.usage.kdl --install
usage-ide-completions generate completion carapace mycli --usage-cmd "mycli --usage-spec" --install
usage-ide-completions generate c warp-workflows mise --usage-cmd "mise usage" --install --force

# Delegate native shell completions (`bash`, `zsh`, `fish`, `powershell`, `elvish`) to `usage`
usage-ide-completions generate completion bash mycli --file mycli.usage.kdl --install
usage-ide-completions generate completion zsh mycli --usage-cmd "mycli --usage-spec" --cache-key 1.2.0 --install
usage-ide-completions generate completion nu mycli --via-usage --file mycli.usage.kdl --install

# Direct `--help` parsing or captured help files
usage-ide-completions --from-help git --help-max-depth 2 --target kdl -o git.usage.kdl
usage-ide-completions --from-help rg --target warp --install
usage-ide-completions --help-file captured-help.txt --target carapace
usage-ide-completions generate completion bash mytool --from-help --help-max-depth 2
usage-ide-completions generate completion kdl mytool --help-file captured-help.txt

# Auto-probe an installed CLI (falls back to `--help` unless `--no-help-fallback` is set)
usage-ide-completions --from-app mise --target warp --install
usage-ide-completions --from-app hk --no-help-fallback --target carapace --install
usage-ide-completions --from-app mytool --spec-args "spec dump" --target inshellisense-json

# Transparent pass-through for all other `usage` commands (honors `--usage-bin` and `JDX_USAGE_BIN`)
usage-ide-completions lint mycli.usage.kdl
usage-ide-completions generate manpage --file mycli.usage.kdl
usage-ide-completions generate markdown --file mycli.usage.kdl
usage-ide-completions exec -- ./scripts/deploy.sh

# Direct `--usage-cmd`, `#USAGE` script, file, or stdin modes
usage-ide-completions -t warp --usage-cmd "mycli --usage-spec" --install --force
usage-ide-completions --from-script ./scripts/deploy.sh --target nushell --install
usage-ide-completions --target warp mycli.usage.kdl -o completions/warp/mycli.ts
usage-ide-completions --target inshellisense mycli.usage.kdl -o completions/inshellisense/mycli.ts
usage-ide-completions --target inshellisense-json mycli.usage.kdl -o completions/inshellisense/mycli.json
mycli --usage-spec | usage-ide-completions --target warp-workflows -o ~/.warp/workflows/mycli.yaml
```

By default, `--install` refuses to replace an existing file at the destination path unless `usage-ide-completions` generated that file previously (or its bytes are already identical). Pass `--force` to replace a hand-written file.

When delegating shells (`bash`, `zsh`, `fish`, `powershell`, `elvish`, or `nu --via-usage`) or forwarding standard `usage` commands (`lint`, `exec`, `bash`, `complete-word`, `generate manpage/markdown/sdk/json`, and others), `usage-ide-completions` locates the real `usage` executable (honoring `--usage-bin` and `JDX_USAGE_BIN`). If a symlink named `usage` points back to `usage-ide-completions`, it skips itself on `PATH` and invokes the next `usage` binary, or exits with a `usage_ide_completions::recursive_usage_binary` diagnostic if no real `usage` binary exists.

CLI errors and panics are rendered through `jdx-err` with diagnostic codes, KDL source spans, and actionable help hints.

## Metadata preserved across targets

- Nested subcommands and visible aliases (hidden commands, hidden flags, hidden args, and hidden aliases are omitted)
- Global / persistent flags (`isPersistent` in `Fig.Spec`, `persistentflags` in Carapace, inherited on subcommand `export extern` blocks in Nushell)
- Repeatable and counted flags (`isRepeatable` in `Fig.Spec`, `*` modifier in Carapace)
- Required flags and optional flag values (`isRequired`, `isOptional`, Carapace `!` and `?` modifiers)
- `require_equals` mapped to `requiresSeparator: true` in `Fig.Spec`
- `conflicts` and `requires` mapped to `exclusiveOn` / `dependsOn` in `Fig.Spec` and `exclusiveflags` in Carapace
- `ValueEnum` / `choices` mapped to `suggestions` in `Fig.Spec`, static choice arrays in Carapace, custom `def "nu-complete ..."` completers in Nushell, and default values in Warp Workflows
- `ValueHint` (`DirPath`, `FilePath`, `AnyPath`, `ExecutablePath`, `CommandName`) mapped to `template: "folders" | "filepaths"` in `Fig.Spec`, `$directories` / `$files` / `$executables` in Carapace, and `directory` / `path` types in Nushell
- `Effect::Destructive` mapped to `isDangerous: true` on commands and flags in `Fig.Spec`

## Feature flags

| Feature | Default | Description |
|---|---|---|
| `kdl` | off | Enables `render_from_kdl`, `render_from_kdl_for_bin`, `render_from_usage_cmd`, `generate_completion`, `delegate_usage_cli_completion`, `forward_usage_cli`, `resolve_real_usage_binary`, `--help` parsing & discovery (`parse_help_text`, `discover_from_help`, `render_from_help`, `render_kdl_from_help`), installed CLI probing (`discover_app_spec`, `render_from_app`), and `#USAGE` script discovery (`discover_script_spec`, `render_from_script_file`) using `usage-lib` (`8.0` with `jdx-err`) |
| `cli` | off | Builds the `usage-ide-completions` binary with `jdx-err/cli` diagnostic rendering and panic hook (enables `kdl`) |

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
