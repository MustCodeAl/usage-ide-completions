//! Transparent `usage` CLI pass-through execution with self-recursion protection.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus, Stdio};

use crate::error::UsageIdeCompletionsError;
use crate::usage_cli::resolve_default_usage_bin;

/// Options controlling how [`forward_usage_cli`] and [`resolve_real_usage_binary`] locate `usage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsagePassthroughOptions {
    usage_bin: String,
    search_paths: Option<Vec<PathBuf>>,
    self_exe_override: Option<PathBuf>,
}

impl Default for UsagePassthroughOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl UsagePassthroughOptions {
    /// Creates pass-through options using [`resolve_default_usage_bin`] (`JDX_USAGE_BIN` or `"usage"`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            usage_bin: resolve_default_usage_bin(),
            search_paths: None,
            self_exe_override: None,
        }
    }

    /// Overrides the `usage` executable name or path to resolve.
    #[must_use]
    pub fn with_usage_bin(mut self, usage_bin: impl Into<String>) -> Self {
        self.usage_bin = usage_bin.into();
        self
    }

    /// Overrides the `PATH` search directories consulted when `usage_bin` is a bare command name.
    #[must_use]
    pub fn with_search_paths<I, P>(mut self, dirs: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        self.search_paths = Some(dirs.into_iter().map(Into::into).collect());
        self
    }

    /// Overrides the current executable path used for self-recursion detection.
    #[must_use]
    pub fn with_self_exe(mut self, exe: impl Into<PathBuf>) -> Self {
        self.self_exe_override = Some(exe.into());
        self
    }

    /// Returns the configured `usage` binary name or path.
    #[must_use]
    pub fn usage_bin(&self) -> &str {
        &self.usage_bin
    }
}

/// Exit status returned by [`forward_usage_cli`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PassthroughExit {
    code: i32,
}

impl PassthroughExit {
    /// Creates a [`PassthroughExit`] from an [`ExitStatus`].
    #[must_use]
    pub fn from_status(status: ExitStatus) -> Self {
        if let Some(code) = status.code() {
            return Self { code };
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt as _;
            if let Some(signal) = status.signal() {
                return Self {
                    code: 128_i32.saturating_add(signal),
                };
            }
        }
        Self { code: 1 }
    }

    /// Returns the numeric process exit code.
    #[must_use]
    pub const fn code(self) -> i32 {
        self.code
    }

    /// Returns `true` if the child exited with code `0`.
    #[must_use]
    pub const fn is_success(self) -> bool {
        self.code == 0
    }

    /// Converts this exit status into a [`std::process::ExitCode`].
    pub fn to_exit_code(self) -> ExitCode {
        u8::try_from(self.code).map_or(ExitCode::FAILURE, ExitCode::from)
    }
}

/// Resolves the real `usage` executable while preventing recursive invocation of this binary.
///
/// When `usage_bin` is a bare name (for example `"usage"`) and the first match on `PATH`
/// canonicalizes to the current executable (such as a symlink `usage -> usage-ide-completions`),
/// subsequent `PATH` entries are searched for the real `usage` binary.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::RecursiveUsageBinary`] if the explicit path or every
/// matching `PATH` entry resolves to the current executable itself, or
/// [`UsageIdeCompletionsError::UsageBinaryResolveIo`] if canonicalizing a path fails unexpectedly.
pub fn resolve_real_usage_binary(
    options: &UsagePassthroughOptions,
) -> Result<PathBuf, UsageIdeCompletionsError> {
    let self_exe = resolve_self_exe(options)?;
    let configured = Path::new(&options.usage_bin);

    if has_path_separator(&options.usage_bin) {
        if let Some(resolved) = match_self_executable(configured, self_exe.as_deref())? {
            return Err(UsageIdeCompletionsError::RecursiveUsageBinary { path: resolved });
        }
        return Ok(configured.to_path_buf());
    }

    let dirs = match &options.search_paths {
        Some(custom) => custom.clone(),
        None => std::env::var_os("PATH")
            .map_or_else(Vec::new, |raw| std::env::split_paths(&raw).collect()),
    };

    let mut skipped_self: Option<PathBuf> = None;
    for dir in dirs {
        for candidate in executable_candidates(&dir, &options.usage_bin) {
            if !is_executable_file(&candidate) {
                continue;
            }
            if let Some(resolved) = match_self_executable(&candidate, self_exe.as_deref())? {
                if skipped_self.is_none() {
                    skipped_self = Some(resolved);
                }
                continue;
            }
            return Ok(candidate);
        }
    }

    if let Some(path) = skipped_self {
        return Err(UsageIdeCompletionsError::RecursiveUsageBinary { path });
    }
    Ok(configured.to_path_buf())
}

/// Forwards `args` transparently to the real `usage` CLI binary, inheriting stdin, stdout, and
/// stderr and returning the child's exact exit code.
///
/// # Errors
/// Returns [`UsageIdeCompletionsError::RecursiveUsageBinary`] if resolving `usage` would recurse
/// into this executable, [`UsageIdeCompletionsError::UsageBinaryResolveIo`] if path resolution
/// hits an unexpected OS error, or [`UsageIdeCompletionsError::UsageCliSpawnIo`] if spawning
/// `usage` fails.
pub fn forward_usage_cli<I, S>(
    args: I,
    options: &UsagePassthroughOptions,
) -> Result<PassthroughExit, UsageIdeCompletionsError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let collected: Vec<std::ffi::OsString> = args
        .into_iter()
        .map(|arg| arg.as_ref().to_os_string())
        .collect();
    let real_bin = resolve_real_usage_binary(options)?;
    let command = collected.first().map_or_else(
        || "(no args)".to_owned(),
        |arg| arg.to_string_lossy().into_owned(),
    );

    let status = Command::new(&real_bin)
        .args(&collected)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|source| UsageIdeCompletionsError::UsageCliSpawnIo {
            usage_bin: real_bin,
            command,
            source,
        })?;

    Ok(PassthroughExit::from_status(status))
}

fn resolve_self_exe(
    options: &UsagePassthroughOptions,
) -> Result<Option<PathBuf>, UsageIdeCompletionsError> {
    if let Some(path) = &options.self_exe_override {
        return match canonicalize_if_present(path)? {
            Some(canon) => Ok(Some(canon)),
            None => Ok(Some(path.clone())),
        };
    }

    match std::env::current_exe() {
        Ok(path) => canonicalize_if_present(&path),
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            Ok(None)
        }
        Err(source) => Err(UsageIdeCompletionsError::UsageBinaryResolveIo {
            path: PathBuf::from("<current_exe>"),
            source,
        }),
    }
}

fn match_self_executable(
    candidate: &Path,
    self_exe: Option<&Path>,
) -> Result<Option<PathBuf>, UsageIdeCompletionsError> {
    let Some(current) = self_exe else {
        return Ok(None);
    };
    let Some(canon) = canonicalize_if_present(candidate)? else {
        return Ok(None);
    };
    Ok((canon == current).then_some(canon))
}

fn canonicalize_if_present(path: &Path) -> Result<Option<PathBuf>, UsageIdeCompletionsError> {
    match fs::canonicalize(path) {
        Ok(resolved) => Ok(Some(resolved)),
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            Ok(None)
        }
        Err(source) => Err(UsageIdeCompletionsError::UsageBinaryResolveIo {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn has_path_separator(raw: &str) -> bool {
    raw.contains('/') || raw.contains('\\')
}

fn executable_candidates(dir: &Path, name: &str) -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let mut out = vec![dir.join(name)];
        if Path::new(name).extension().is_none() {
            for ext in ["exe", "cmd", "bat", "com"] {
                out.push(dir.join(format!("{name}.{ext}")));
            }
        }
        out
    }
    #[cfg(not(windows))]
    {
        vec![dir.join(name)]
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<UsagePassthroughOptions>();
    assert_send_sync::<PassthroughExit>();
};
