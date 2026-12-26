# Changelog

All notable changes to `usage-ide-completions` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
