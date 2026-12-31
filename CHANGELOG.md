# Changelog

All notable changes to `usage-ide-completions` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-31

### Changed

- Upgraded `usage-rs` and `usage-lib` from `7.7` to `8.0` (breaking public API bump since `usage_rs::spec::Spec` appears in the public API).
- Migrated `src/model.rs` to the `usage-rs` `8.0` table-backed `FlagMetaRef` / `ArgMetaRef` and `FlagRef` / `ArgRef` accessors.

## [0.1.1] - 2026-12-31

### Changed

- Extracted leaf `target` and `format` modules to eliminate circular module dependencies and cross-renderer coupling.
- Streamed indentation, JS/YAML string lists, Carapace subcommand trees, and Nushell choice arrays directly into output buffers without intermediate temporary buffers.
- Returned borrowed `Cow<'_, str>` from `FlagModel::primary_key` and decomposed `flag_from_meta`, `flag_from_kdl`, and `render_extern` into focused helpers.
- Added `Default` for `IdeTarget` (`IdeTarget::Warp`) and `Hash` derives on `HeaderComment`, `ModuleExport`, `FigDialect`, `FigOptions`, `WarpWorkflow`, and `WarpWorkflowArg`.
- Enabled full BeautifulRust pedantic Clippy lints with `clippy.toml` and removed `as` conversions and `#[expect(clippy::panic_in_result_fn)]` in tests.

### Fixed

- Escaped ASCII control characters in Nushell double-quoted strings and DEL (`\u007f`) in YAML strings; quoted YAML reserved keywords (`true`, `false`, `yes`, `no`, `on`, `off`, `null`) and numeric keys in Carapace flag completions.
- Disambiguated Nushell choice completer names when a flag and positional argument share the same name, and deduplicated colliding sanitized positional argument names.
- Deduplicated Warp Workflow tags when a top-level subcommand matches the binary name, and normalized blank `Spec` binary/name fallback to `"cli"` for compiled specs to match KDL parsing.
- Added `--target=<VAL>`, `--out=<PATH>`, `-` (stdin), `--` (end-of-options), and unexpected extra positional argument validation to the `usage-ide-completions` CLI binary.

## [0.1.0] - 2026-12-26

### Added

- Multi-target IDE-style terminal completion generators from compiled `usage-rs` (`7.7`) specs:
  - Warp Terminal (`IdeTarget::Warp`) using the open-source `withfig/autocomplete` (`Fig.Spec`) TypeScript format
  - Microsoft Inshellisense TypeScript (`IdeTarget::Inshellisense`) with `@withfig/autocomplete-types` reference
  - Microsoft Inshellisense and runtime JSON (`IdeTarget::InshellisenseJson`, `render_fig_json_value`)
  - Carapace YAML (`IdeTarget::Carapace`, `render_carapace_spec`) with flags, persistent flags, exclusive flags, choices, file/directory/executable macros, and positional/variadic completions
  - Nushell typed `export extern` modules (`IdeTarget::Nushell`, `render_nushell_externs`) with custom choice completers, global flag inheritance, and `path`/`directory` types
  - Warp Terminal Workflows YAML (`IdeTarget::WarpWorkflows`, `workflows_from_spec`, `render_warp_workflows_yaml`)
  - Generic `withfig/autocomplete` `Fig.Spec` dialect (`IdeTarget::Fig`, `render_fig_spec`, `FigOptions`)
- Optional `kdl` feature (`usage-lib` `7.7`) adding `render_from_kdl` for converting `.usage.kdl` files directly to every target.
- Optional `cli` feature providing the `usage-ide-completions` binary for converting `.usage.kdl` files or stdin from the command line.
