//! Quote-aware command splitting for `--usage-cmd` without invoking a shell interpreter.

use crate::error::UsageIdeCompletionsError;

/// Parsed program and argument list from a `--usage-cmd` string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageCommandSpec {
    program: String,
    args: Vec<String>,
}

impl UsageCommandSpec {
    /// Parses a command string using POSIX-style single quotes, double quotes, and backslash escapes.
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::InvalidUsageCommand`] if `command` is empty, has a
    /// trailing escape, or has an unclosed quote.
    pub fn parse(command: &str) -> Result<Self, UsageIdeCompletionsError> {
        let words = split_command_words(command)?;
        let mut iter = words.into_iter();
        let Some(program) = iter.next().filter(|prog| !prog.is_empty()) else {
            return Err(UsageIdeCompletionsError::InvalidUsageCommand(
                "command must not be empty".to_owned(),
            ));
        };
        Ok(Self {
            program,
            args: iter.collect(),
        })
    }

    /// Constructs a [`UsageCommandSpec`] directly from a program name and argument list.
    ///
    /// # Errors
    /// Returns [`UsageIdeCompletionsError::InvalidUsageCommand`] if `program` is blank.
    pub fn from_parts<I, S>(
        program: impl Into<String>,
        args: I,
    ) -> Result<Self, UsageIdeCompletionsError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let program = program.into();
        if program.trim().is_empty() {
            return Err(UsageIdeCompletionsError::InvalidUsageCommand(
                "program name must not be empty".to_owned(),
            ));
        }
        Ok(Self {
            program,
            args: args.into_iter().map(Into::into).collect(),
        })
    }

    /// Returns the executable name or path.
    #[must_use]
    pub fn program(&self) -> &str {
        &self.program
    }

    /// Returns the arguments passed to [`Self::program`].
    #[must_use]
    pub fn args(&self) -> &[String] {
        &self.args
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuoteState {
    Unquoted,
    Single,
    Double,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenActivity {
    Idle,
    Active,
}

fn split_command_words(input: &str) -> Result<Vec<String>, UsageIdeCompletionsError> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut state = QuoteState::Unquoted;
    let mut activity = TokenActivity::Idle;
    let mut chars = input.chars();

    while let Some(ch) = chars.next() {
        match state {
            QuoteState::Unquoted => match ch {
                c if c.is_whitespace() => {
                    if activity == TokenActivity::Active {
                        words.push(std::mem::take(&mut current));
                        activity = TokenActivity::Idle;
                    }
                }
                '\'' => {
                    state = QuoteState::Single;
                    activity = TokenActivity::Active;
                }
                '"' => {
                    state = QuoteState::Double;
                    activity = TokenActivity::Active;
                }
                '\\' => {
                    let escaped = chars.next().ok_or_else(|| {
                        UsageIdeCompletionsError::InvalidUsageCommand(
                            "trailing backslash escape".to_owned(),
                        )
                    })?;
                    current.push(escaped);
                    activity = TokenActivity::Active;
                }
                other => {
                    current.push(other);
                    activity = TokenActivity::Active;
                }
            },
            QuoteState::Single => {
                if ch == '\'' {
                    state = QuoteState::Unquoted;
                } else {
                    current.push(ch);
                }
            }
            QuoteState::Double => match ch {
                '"' => state = QuoteState::Unquoted,
                '\\' => {
                    let next = chars.next().ok_or_else(|| {
                        UsageIdeCompletionsError::InvalidUsageCommand(
                            "unclosed double quote".to_owned(),
                        )
                    })?;
                    if matches!(next, '"' | '\\' | '$' | '`') {
                        current.push(next);
                    } else {
                        current.push('\\');
                        current.push(next);
                    }
                }
                other => current.push(other),
            },
        }
    }

    match state {
        QuoteState::Single => {
            return Err(UsageIdeCompletionsError::InvalidUsageCommand(
                "unclosed single quote".to_owned(),
            ));
        }
        QuoteState::Double => {
            return Err(UsageIdeCompletionsError::InvalidUsageCommand(
                "unclosed double quote".to_owned(),
            ));
        }
        QuoteState::Unquoted => {}
    }

    if activity == TokenActivity::Active {
        words.push(current);
    }
    Ok(words)
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<UsageCommandSpec>();
};
