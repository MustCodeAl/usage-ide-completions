//! Warp Terminal Workflows (`~/.warp/workflows/<bin>.yaml`) generator.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::format::{unique_ident, write_yaml_str};
use crate::model::{CliModel, CmdModel, Requirement};

/// One parameterized argument in a Warp Workflow.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WarpWorkflowArg {
    /// Placeholder variable name used as `{{name}}` in the command template.
    pub name: String,
    /// Human-readable description shown in Warp's workflow palette.
    pub description: String,
    /// Optional default value prefilled by Warp.
    pub default_value: Option<String>,
}

/// One parameterized Warp Terminal Workflow entry.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<WarpWorkflow>();
    assert_send_sync::<WarpWorkflowArg>();
};

/// Synthesizes one [`WarpWorkflow`] per visible leaf subcommand of `model`.
#[must_use]
pub(crate) fn synthesize_workflows(model: &CliModel) -> Vec<WarpWorkflow> {
    let mut out = Vec::new();
    let mut path: Vec<&str> = vec![&model.name];
    collect_workflows(&model.root, &model.name, &mut path, &mut out);
    if out.is_empty() {
        out.push(build_workflow(&model.root, &model.name, &[&model.name]));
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
        path.push(&sub.name);
        collect_workflows(sub, bin, path, out);
        path.pop();
    }
}

fn build_workflow(cmd: &CmdModel, bin: &str, path: &[&str]) -> WarpWorkflow {
    let name = path.join(" ");
    let mut command = name.clone();
    let mut arguments = Vec::new();
    let mut used_vars = BTreeSet::new();

    for flag in &cmd.flags {
        if flag.requirement == Requirement::Required
            && let Some(ref val) = flag.value
            && let Some(token) = flag.primary_token()
            && let Some(key) = flag.primary_key()
        {
            let var = unique_ident(&key, &mut used_vars);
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
            let var = unique_ident(&arg.name, &mut used_vars);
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
    if let Some(&first_sub) = path.get(1)
        && first_sub != bin
    {
        tags.push(first_sub.to_owned());
    }
    let description = cmd
        .description
        .clone()
        .unwrap_or_else(|| format!("Run `{name}`"));
    WarpWorkflow {
        name,
        command,
        description,
        tags,
        arguments,
    }
}

/// Renders a slice of [`WarpWorkflow`] entries into a multi-document Warp Workflows YAML file.
#[must_use]
pub fn render_warp_workflows_yaml(workflows: &[WarpWorkflow]) -> String {
    let mut out = String::with_capacity(workflows.len().saturating_mul(256));
    for wf in workflows {
        out.push_str("---\nname: ");
        write_yaml_str(&mut out, &wf.name);
        out.push_str("\ncommand: ");
        write_yaml_str(&mut out, &wf.command);
        out.push_str("\ndescription: ");
        write_yaml_str(&mut out, &wf.description);
        out.push('\n');
        if !wf.tags.is_empty() {
            out.push_str("tags:\n");
            for tag in &wf.tags {
                out.push_str("  - ");
                write_yaml_str(&mut out, tag);
                out.push('\n');
            }
        }
        if !wf.arguments.is_empty() {
            out.push_str("arguments:\n");
            for arg in &wf.arguments {
                out.push_str("  - name: ");
                write_yaml_str(&mut out, &arg.name);
                out.push_str("\n    description: ");
                write_yaml_str(&mut out, &arg.description);
                out.push('\n');
                if let Some(ref def) = arg.default_value {
                    out.push_str("    default_value: ");
                    write_yaml_str(&mut out, def);
                    out.push('\n');
                }
            }
        }
    }
    out
}
