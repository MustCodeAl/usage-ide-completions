# usage-ide-completions

Generate IDE-style terminal completion specs and Warp Workflows directly from compiled [`usage-rs`](https://usage.jdx.dev) CLIs or `.usage.kdl` files.

`usage-ide-completions` targets modern interactive completion menus and shells from one source of truth:

| Target (`IdeTarget`) | CLI `--target` | Extension | Format & consumer |
|---|---|---|---|
| `IdeTarget::Warp` | `warp` | `.ts` | Warp Terminal (`withfig/autocomplete` `Fig.Spec` TypeScript) |
| `IdeTarget::Inshellisense` | `inshellisense` | `.ts` | Microsoft Inshellisense (`withfig/autocomplete` `Fig.Spec` TypeScript with `@withfig/autocomplete-types`) |
| `IdeTarget::InshellisenseJson` | `inshellisense-json` | `.json` | Pure JSON `withfig/autocomplete` (`Fig.Spec`) object for Inshellisense and runtime tooling |
| `IdeTarget::Carapace` | `carapace` | `.yaml` | Carapace (`carapace-spec`) YAML powering Bash, Zsh, Fish, Nushell, PowerShell, Elvish, Oil, Xonsh, and Cmd |
| `IdeTarget::Nushell` | `nushell` | `.nu` | Typed Nushell `export extern` definitions with custom choice completers |
| `IdeTarget::WarpWorkflows` | `warp-workflows` | `.yaml` | Parameterized Warp Terminal Workflows (`~/.warp/workflows/<bin>.yaml`) |
| `IdeTarget::Fig` | `fig` | `.ts` | Generic open-source `withfig/autocomplete` (`Fig.Spec`) TypeScript module |

The TypeScript completion format emitted by `warp`, `inshellisense`, and `fig` is the open-source MIT [`withfig/autocomplete`](https://github.com/withfig/autocomplete) (`Fig.Spec`) schema. Fig is no longer a standalone terminal after its acquisition by AWS (Amazon CodeWhisperer for Command Line, Amazon Q Developer CLI, and Kiro CLI), while the open-source `Fig.Spec` format remains the shared spec schema consumed by Warp Terminal, Microsoft Inshellisense, and community completion runtimes.

## Installation

Add `usage-ide-completions` to `Cargo.toml`:

```toml
[dependencies]
usage-rs = "8.0"
usage-ide-completions = "0.2"
```

To parse `.usage.kdl` files directly via `usage-lib`, enable the `kdl` feature:

```toml
[dependencies]
usage-ide-completions = { version = "0.2", features = ["kdl"] }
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

### Converting `.usage.kdl` files (`kdl` feature)

With `features = ["kdl"]`, render any Usage KDL document directly without compiling the target CLI in Rust:

```rust
use usage_ide_completions::{IdeTarget, render_from_kdl};

let kdl = r#"
name "acme"
bin "acme"
about "Manage workspace tasks"
cmd "check" help="Run checks" {
    flag "-f --format <format>" help="Output format" {
        arg "<format>" {
            choices "json" "yaml" "text"
        }
    }
}
"#;

let warp_ts = render_from_kdl(kdl, IdeTarget::Warp)?;
let carapace_yaml = render_from_kdl(kdl, IdeTarget::Carapace)?;
# Ok::<(), usage_ide_completions::UsageIdeCompletionsError>(())
```

## CLI usage

With `--features cli`, the `usage-ide-completions` binary reads a `.usage.kdl` file (or stdin) and writes the selected completion format to stdout or `-o <path>`:

```bash
# Warp Terminal TypeScript spec (default target)
usage-ide-completions --target warp mycli.usage.kdl -o completions/warp/mycli.ts

# Microsoft Inshellisense TypeScript or pure JSON
usage-ide-completions --target inshellisense mycli.usage.kdl -o completions/inshellisense/mycli.ts
usage-ide-completions --target inshellisense-json mycli.usage.kdl -o completions/inshellisense/mycli.json

# Carapace YAML spec
usage-ide-completions --target carapace mycli.usage.kdl -o mycli.yaml

# Nushell typed extern module
usage-ide-completions --target nushell mycli.usage.kdl -o mycli.nu

# Warp Workflows YAML (from stdin)
mycli --usage-spec | usage-ide-completions --target warp-workflows -o ~/.warp/workflows/mycli.yaml
```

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
| `kdl` | off | Enables `render_from_kdl` using `usage-lib` (`8.0`) |
| `cli` | off | Builds the `usage-ide-completions` binary (enables `kdl`) |

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
