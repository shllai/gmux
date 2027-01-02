//! Embedded static agent skill bundle (`gmux skill [topic]`) per `shll standards skill`.

use std::io::{self, Write};

/// Canonical core skill bundle embedded verbatim from `docs/site/skill.md`.
pub const CORE_SKILL: &str = include_str!("../../../docs/site/skill.md");

/// Shipped content topic names (empty: `gmux` ships only the core bundle).
pub const TOPICS: &[&str] = &[];

/// Render `gmux skill [topic]` to `out`.
///
/// - `None` -> writes `CORE_SKILL` byte-for-byte.
/// - `Some("topics")` -> writes topic names one per line (0 bytes when `TOPICS` is empty).
/// - `Some(other)` -> returns `Err(message)` (caller maps to `CliError::Usage`, exit 2).
pub fn write_skill(topic: Option<&str>, mut out: impl Write) -> Result<(), SkillError> {
    match topic {
        None => write_all_ignoring_broken_pipe(&mut out, CORE_SKILL.as_bytes()),
        Some("topics") => {
            for name in TOPICS {
                write_all_ignoring_broken_pipe(&mut out, name.as_bytes())?;
                write_all_ignoring_broken_pipe(&mut out, b"\n")?;
            }
            Ok(())
        }
        Some(unknown) => Err(SkillError::UnknownTopic(unknown.to_string())),
    }
}

fn write_all_ignoring_broken_pipe(out: &mut impl Write, bytes: &[u8]) -> Result<(), SkillError> {
    match out.write_all(bytes) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err(SkillError::Io(err)),
    }
}

#[derive(Debug)]
pub enum SkillError {
    UnknownTopic(String),
    Io(io::Error),
}

impl std::fmt::Display for SkillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownTopic(topic) => {
                if TOPICS.is_empty() {
                    write!(
                        f,
                        "unknown skill topic `{topic}` (gmux ships no topic pages; run `gmux skill` for the core bundle or `gmux skill topics`)"
                    )
                } else {
                    write!(
                        f,
                        "unknown skill topic `{topic}` (valid topics: {})",
                        TOPICS.join(", ")
                    )
                }
            }
            Self::Io(err) => write!(f, "failed to write skill output: {err}"),
        }
    }
}

impl std::error::Error for SkillError {}
