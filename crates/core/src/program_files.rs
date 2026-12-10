//! What the files of programs say about themselves (ADR-025).
//!
//! A program file carries a description and a company name in its version information. Anyone
//! can write anything there, so SpiderRed never trusts it: the UI says "describes itself as"
//! and "SpiderRed has not checked this". The text is cleaned here, because it comes from files
//! that SpiderRed knows nothing about.

use std::collections::{BTreeMap, BTreeSet};

use crate::api::{About, AboutSource};
use crate::directory;
use crate::net_source::ProgramFile;

/// The longest description or company that is kept, in characters.
const MAX_TEXT_CHARS: usize = 64;

/// How many programs are remembered. More are ignored.
pub(crate) const MAX_PROGRAMS: usize = 2000;

/// One row of the `program_files` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramFileRow {
    /// Program name to show.
    pub program: String,
    /// What its file says it is. `None` when the files of this name disagree.
    pub description: Option<String>,
    /// The company its file names.
    pub company: Option<String>,
    /// Files with this name said different things, so SpiderRed shows nothing about it.
    pub mixed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Described {
    Says {
        description: String,
        company: Option<String>,
    },
    Mixed,
}

/// What program files said, by program name.
#[derive(Debug, Clone, Default)]
pub struct ProgramFiles {
    by_program: BTreeMap<String, Described>,
}

impl ProgramFiles {
    /// Starts with what the database holds.
    pub fn from_saved(rows: Vec<ProgramFileRow>) -> Self {
        let mut files = Self::default();
        for row in rows {
            let described = if row.mixed {
                Described::Mixed
            } else {
                let Some(description) = row.description.as_deref().and_then(clean) else {
                    continue;
                };
                Described::Says {
                    description,
                    company: row.company.as_deref().and_then(clean),
                }
            };
            if files.by_program.len() < MAX_PROGRAMS {
                files.by_program.insert(row.program, described);
            }
        }
        files
    }

    /// Notes what one file said. Programs the directory knows are ignored, and so is a
    /// description that only repeats the file name. When two files with one name say different
    /// things, the name is marked as mixed and nothing is shown for it.
    pub fn record(&mut self, file: &ProgramFile) {
        if directory::program(&file.program).is_some() {
            return;
        }
        let Some(description) = file.description.as_deref().and_then(clean) else {
            return;
        };
        if letters(&description) == letters(&file.program) {
            return;
        }
        let said = Described::Says {
            description,
            company: file.company.as_deref().and_then(clean),
        };
        match self.by_program.get_mut(&file.program) {
            Some(known) => {
                if *known != said {
                    *known = Described::Mixed;
                }
            }
            None => {
                if self.by_program.len() < MAX_PROGRAMS {
                    self.by_program.insert(file.program.clone(), said);
                }
            }
        }
    }

    /// The words for a program: the directory's, else what its file says about itself.
    pub fn about(&self, program: &str) -> Option<About> {
        if let Some(about) = directory::about_program(program) {
            return Some(about);
        }
        match self.by_program.get(program)? {
            Described::Says {
                description,
                company,
            } => Some(About {
                title: description.clone(),
                category: None,
                explanation: None,
                made_by: company.clone(),
                source: AboutSource::ProgramFile,
            }),
            Described::Mixed => None,
        }
    }

    /// The rows to save for these programs: those that have something to say. Each name once.
    pub fn rows_for<'a>(&self, programs: impl IntoIterator<Item = &'a str>) -> Vec<ProgramFileRow> {
        let names: BTreeSet<&str> = programs.into_iter().collect();
        names
            .into_iter()
            .filter_map(|program| {
                let row = match self.by_program.get(program)? {
                    Described::Says {
                        description,
                        company,
                    } => ProgramFileRow {
                        program: program.to_owned(),
                        description: Some(description.clone()),
                        company: company.clone(),
                        mixed: false,
                    },
                    Described::Mixed => ProgramFileRow {
                        program: program.to_owned(),
                        description: None,
                        company: None,
                        mixed: true,
                    },
                };
                Some(row)
            })
            .collect()
    }

    /// How many programs have something to say, or disagree.
    pub fn len(&self) -> usize {
        self.by_program.len()
    }

    /// No program has anything to say.
    pub fn is_empty(&self) -> bool {
        self.by_program.is_empty()
    }
}

/// Makes the text of a file safe to show: control characters become spaces, characters that
/// are invisible or that turn text around are dropped, the registered and trademark signs go,
/// spaces are tidied and the text is cut to [`MAX_TEXT_CHARS`] characters. `None` when nothing
/// is left.
pub fn clean(text: &str) -> Option<String> {
    let spaced: String = text
        .chars()
        .filter(|c| !is_invisible(*c) && !matches!(c, '\u{00AE}' | '\u{2122}'))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let tidy = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = tidy.chars().take(MAX_TEXT_CHARS).collect();
    let cut = cut.trim_end().to_owned();
    (!cut.is_empty()).then_some(cut)
}

/// Zero-width characters, the marks that switch the writing direction, and the byte order mark.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
    )
}

/// The letters and digits of a name in lower case: "Setup Tool" and "setuptool" are the same.
fn letters(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(program: &str, description: Option<&str>, company: Option<&str>) -> ProgramFile {
        ProgramFile {
            program: program.to_owned(),
            description: description.map(str::to_owned),
            company: company.map(str::to_owned),
        }
    }

    #[test]
    fn cleans_control_and_direction_characters() {
        assert_eq!(
            clean("  Photo\u{0}\tViewer\r\n\u{202E}Pro\u{200B}  "),
            Some("Photo Viewer Pro".to_owned())
        );
        assert_eq!(clean("Tool\u{00AE} \u{2122}"), Some("Tool".to_owned()));
        assert_eq!(clean(" \u{202E}\u{0}\t "), None);
        assert_eq!(clean(""), None);
    }

    #[test]
    fn cuts_long_text_at_64_characters() {
        let long = "ä".repeat(200);
        let cut = clean(&long).expect("text is left");
        assert_eq!(cut.chars().count(), 64);
        // No half a character: the string is valid and every character is whole.
        assert!(cut.chars().all(|c| c == 'ä'));
    }

    #[test]
    fn describes_a_program_by_what_its_file_says() {
        let mut files = ProgramFiles::default();
        files.record(&file(
            "photoviewer",
            Some("Fast Photo Viewer"),
            Some("Example Ltd"),
        ));

        let about = files.about("photoviewer").expect("described");
        assert_eq!(about.title, "Fast Photo Viewer");
        assert_eq!(about.made_by.as_deref(), Some("Example Ltd"));
        assert_eq!(about.source, AboutSource::ProgramFile);
        assert_eq!(about.category, None);
        assert_eq!(about.explanation, None);
        assert_eq!(files.about("other"), None);
    }

    #[test]
    fn drops_a_description_that_only_repeats_the_file_name() {
        let mut files = ProgramFiles::default();
        files.record(&file("photoviewer", Some("Photo Viewer"), None));
        files.record(&file("tool", Some("TOOL"), Some("Example Ltd")));
        files.record(&file("quiet", None, Some("Example Ltd")));
        assert!(files.is_empty());
    }

    #[test]
    fn marks_a_name_mixed_when_files_disagree() {
        let mut files = ProgramFiles::default();
        files.record(&file("setupx", Some("Installer for Alpha"), None));
        files.record(&file("setupx", Some("Installer for Alpha"), None));
        assert!(files.about("setupx").is_some());

        files.record(&file("setupx", Some("Installer for Beta"), None));
        assert_eq!(files.about("setupx"), None);
        // It stays mixed, whatever comes next.
        files.record(&file("setupx", Some("Installer for Alpha"), None));
        assert_eq!(files.about("setupx"), None);
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn ignores_programs_in_the_directory() {
        let mut files = ProgramFiles::default();
        files.record(&file(
            "msedge",
            Some("Totally Something Else"),
            Some("Someone"),
        ));
        assert!(files.is_empty());
        // The directory still answers for it.
        assert_eq!(
            files.about("msedge").expect("known").source,
            AboutSource::Directory
        );
    }

    #[test]
    fn hands_out_the_rows_for_the_programs_asked_about() {
        let mut files = ProgramFiles::default();
        files.record(&file("photoviewer", Some("Fast Photo Viewer"), None));
        files.record(&file("setupx", Some("A"), None));
        files.record(&file("setupx", Some("B"), None));
        files.record(&file("other", Some("Other Thing"), None));

        let rows = files.rows_for(["setupx", "photoviewer", "photoviewer", "unknown"]);
        assert_eq!(
            rows,
            vec![
                ProgramFileRow {
                    program: "photoviewer".to_owned(),
                    description: Some("Fast Photo Viewer".to_owned()),
                    company: None,
                    mixed: false,
                },
                ProgramFileRow {
                    program: "setupx".to_owned(),
                    description: None,
                    company: None,
                    mixed: true,
                },
            ]
        );
    }

    #[test]
    fn starts_from_the_saved_rows_and_notices_a_new_disagreement() {
        let mut files = ProgramFiles::from_saved(vec![
            ProgramFileRow {
                program: "photoviewer".to_owned(),
                description: Some("Fast Photo Viewer".to_owned()),
                company: Some("Example Ltd".to_owned()),
                mixed: false,
            },
            ProgramFileRow {
                program: "setupx".to_owned(),
                description: None,
                company: None,
                mixed: true,
            },
        ]);
        assert!(files.about("photoviewer").is_some());
        assert_eq!(files.about("setupx"), None);

        files.record(&file("photoviewer", Some("Another Viewer"), None));
        assert_eq!(files.about("photoviewer"), None);
    }

    #[test]
    fn keeps_to_the_most_programs_it_remembers() {
        let mut files = ProgramFiles::default();
        for number in 0..(MAX_PROGRAMS + 10) {
            files.record(&file(
                &format!("program{number}"),
                Some("Something Else"),
                None,
            ));
        }
        assert_eq!(files.len(), MAX_PROGRAMS);
    }
}
