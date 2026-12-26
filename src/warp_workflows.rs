//! Warp Terminal Workflows (`~/.warp/workflows/<bin>.yaml`) generator.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::carapace::yaml_str;
use crate::model::{CliModel, CmdModel, Requirement};

/// One parameterized argument in a Warp Workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarpWorkflowArg {
    /// Placeholder variable name used as `{{name}}` in the command template.
    pub name: String,
    /// Human-readable description shown in Warp's workflow palette.
    pub description: String,
    /// Optional default value prefilled by Warp.
    pub default_value: Option<String>,
}

/// One parameterized Warp Terminal Workflow entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarpWorkflow {
    /// Display title shown in Warp's Command Search / Workflows UI.
    pub name: String,
    /// Command line template with optional `{{arg}}` placeholders.
    pub command: String,
    /// Description shown below the workflow title.
    pub description: String,
    /// Search tags attached to this workflow.
    pub tags: Vec<String>,
    /// Parameterized arguments referenced by `command`.
    pub arguments: Vec<WarpWorkflowArg>,
}

/// Synthesizes one [`WarpWorkflow`] per visible leaf subcommand of `model`.
#[must_use]
pub(crate) fn synthesize_workflows(model: &CliModel) -> Vec<WarpWorkflow> {
    let mut out = Vec::new();
    let mut path = vec![model.name.as_str()];
    collect_workflows(&model.root, &model.name, &mut path, &mut out);
    if out.is_empty() {
        out.push(build_workflow(
            &model.root,
            &model.name,
            &[model.name.as_str()],
        ));
    }
    out
}

fn collect_workflows<'a>(
    cmd: &'a CmdModel,
    bin: &str,
    path: &mut Vec<&'a str>,
    out: &mut Vec<WarpWorkflow>,
) {
    if cmd.subcommands.is_empty() {
        if path.len() > 1 {
            out.push(build_workflow(cmd, bin, path));
        }
        return;
    }
    for sub in &cmd.subcommands {
        path.push(sub.name.as_str());
        collect_workflows(sub, bin, path, out);
        path.pop();
    }
}

fn build_workflow(cmd: &CmdModel, bin: &str, path: &[&str]) -> WarpWorkflow {
    let mut command = path.join(" ");
    let mut arguments = Vec::new();
    let mut used_vars = BTreeSet::new();

    for flag in &cmd.flags {
        if flag.requirement == Requirement::Required
            && let Some(ref val) = flag.value
            && let Some(token) = flag.primary_token()
            && let Some(key) = flag.primary_key()
        {
            let var = unique_var_name(&key, &mut used_vars);
            let _ = write!(command, " {token} {{{{{var}}}}}");
            arguments.push(WarpWorkflowArg {
                name: var,
                description: flag
                    .description
                    .clone()
                    .unwrap_or_else(|| format!("Value for {token}")),
                default_value: val.choices.first().cloned(),
            });
        }
    }

    for arg in &cmd.args {
        if arg.requirement == Requirement::Required {
            let var = unique_var_name(&arg.name, &mut used_vars);
            let _ = write!(command, " {{{{{var}}}}}");
            arguments.push(WarpWorkflowArg {
                name: var,
                description: arg
                    .description
                    .clone()
                    .unwrap_or_else(|| format!("Positional argument {}", arg.name)),
                default_value: arg.choices.first().cloned(),
            });
        }
    }

    let mut tags = vec![bin.to_owned()];
    if let Some(&first_sub) = path.get(1) {
        tags.push(first_sub.to_owned());
    }
    WarpWorkflow {
        name: path.join(" "),
        command,
        description: cmd
            .description
            .clone()
            .unwrap_or_else(|| format!("Run `{}`", path.join(" "))),
        tags,
        arguments,
    }
}

fn unique_var_name(raw: &str, used: &mut BTreeSet<String>) -> String {
    let base: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let base = base.trim_matches('_');
    let base = if base.is_empty() { "arg" } else { base };
    if used.insert(base.to_owned()) {
        return base.to_owned();
    }
    let mut idx = 2_u32;
    loop {
        let candidate = format!("{base}_{idx}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        idx = idx.saturating_add(1);
    }
}

/// Renders a slice of [`WarpWorkflow`] entries into a multi-document Warp Workflows YAML file.
#[must_use]
pub fn render_warp_workflows_yaml(workflows: &[WarpWorkflow]) -> String {
    let mut out = String::with_capacity(workflows.len() * 256);
    for wf in workflows {
        out.push_str("---\n");
        let _ = writeln!(out, "name: {}", yaml_str(&wf.name));
        let _ = writeln!(out, "command: {}", yaml_str(&wf.command));
        let _ = writeln!(out, "description: {}", yaml_str(&wf.description));
        if !wf.tags.is_empty() {
            out.push_str("tags:\n");
            for tag in &wf.tags {
                let _ = writeln!(out, "  - {}", yaml_str(tag));
            }
        }
        if !wf.arguments.is_empty() {
            out.push_str("arguments:\n");
            for arg in &wf.arguments {
                let _ = writeln!(out, "  - name: {}", yaml_str(&arg.name));
                let _ = writeln!(out, "    description: {}", yaml_str(&arg.description));
                if let Some(ref def) = arg.default_value {
                    let _ = writeln!(out, "    default_value: {}", yaml_str(def));
                }
            }
        }
    }
    out
}
