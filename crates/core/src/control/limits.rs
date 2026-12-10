//! How much a person can ask of blocking (ADR-030). The numbers keep a mistake small and the
//! work of applying rules bounded.

/// Most rules of every kind.
pub(crate) const MAX_RULES: usize = 200;

/// Most rules about programs.
pub const MAX_PROGRAM_RULES: usize = 50;

/// Most rules that block a whole device.
pub(crate) const MAX_DEVICE_RULES: usize = 50;

/// Most website names in one rule.
pub(crate) const MAX_NAMES_PER_RULE: usize = 8;

/// Most program files that are blocked for one program name.
pub(crate) const MAX_PATHS_PER_PROGRAM: usize = 16;

/// Most program names whose files are remembered.
pub(crate) const MAX_KNOWN_PROGRAMS: usize = 2000;

/// Most changes that are kept in the list.
pub const MAX_CHANGES: usize = 50;

/// Most characters in the name of a program.
pub(crate) const MAX_PROGRAM_NAME_CHARS: usize = 64;
