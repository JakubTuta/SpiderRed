//! A directory of common programs and websites, with plain explanations (ADR-025).
//!
//! The data is written by hand, lives in `crates/core/data/*.tsv` and is built into the program.
//! Nothing is downloaded. A program is found by its file name, a website by the longest known
//! ending of its name.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::api::{
    About, AboutSource, Connection, ConnectionAbout, KindUsage, NamedUsage, RemoteKind,
    ServiceCategory,
};
use crate::net_source::{PROTECTED_PROGRAM, SYSTEM_PROGRAM, UNKNOWN_PROGRAM};
use crate::program_files::ProgramFiles;
use crate::public_suffix::registrable_domain;

/// `id<TAB>category<TAB>made by<TAB>title<TAB>explanation`, with `#` comment lines.
const SERVICE_DATA: &str = include_str!("../data/services.tsv");

/// `file name<TAB>service id`, with `#` comment lines.
const PROGRAM_DATA: &str = include_str!("../data/programs.tsv");

/// `ending of a website name<TAB>service id`, with `#` comment lines.
const WEBSITE_DATA: &str = include_str!("../data/websites.tsv");

/// The services that stand for the three special program names. They are matched by the exact
/// name in the UI, not by a file name.
const SYSTEM_ID: &str = "windows-system";
const PROTECTED_ID: &str = "protected-program";
const UNKNOWN_ID: &str = "unknown-program";

/// One program or website that the directory knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Service {
    /// Short name for the service, in lower case with dashes. Several file names and website
    /// names can share one.
    pub id: &'static str,
    /// What kind of thing it is.
    pub category: ServiceCategory,
    /// Who makes it, when that is known.
    pub made_by: Option<&'static str>,
    /// A name people know, for example "Microsoft Edge Update".
    pub title: &'static str,
    /// One or two short sentences.
    pub explanation: &'static str,
}

impl Service {
    /// The words for the UI.
    pub fn about(&self) -> About {
        About {
            title: self.title.to_owned(),
            category: Some(self.category),
            explanation: Some(self.explanation.to_owned()),
            made_by: self.made_by.map(str::to_owned),
            source: AboutSource::Directory,
        }
    }
}

/// The service for a program name as the UI shows it: a file name without `.exe`, or one of the
/// three special names. `None` when the directory does not know the program.
pub fn program(name: &str) -> Option<&'static Service> {
    let directory = &*DIRECTORY;
    let id = match name {
        SYSTEM_PROGRAM => SYSTEM_ID,
        PROTECTED_PROGRAM => PROTECTED_ID,
        UNKNOWN_PROGRAM => UNKNOWN_ID,
        _ => {
            let index = directory.programs.get(name.to_lowercase().as_str())?;
            return directory.services.get(*index);
        }
    };
    let index = directory.by_id.get(id)?;
    directory.services.get(*index)
}

/// The service for a website name. The longest known ending wins, and an ending only matches
/// at a dot: `www.youtube.com` is `youtube.com`, `notyoutube.com` is nothing. `None` when the
/// directory does not know the website.
pub fn website(host: &str) -> Option<&'static Service> {
    let directory = &*DIRECTORY;
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let mut candidate = host.as_str();
    loop {
        if let Some(index) = directory.websites.get(candidate) {
            return directory.services.get(*index);
        }
        candidate = candidate.split_once('.')?.1;
    }
}

/// The words for a program, from the directory.
pub(crate) fn about_program(name: &str) -> Option<About> {
    program(name).map(Service::about)
}

/// The words for a website, from the directory.
pub(crate) fn about_website(host: &str) -> Option<About> {
    website(host).map(Service::about)
}

/// How many website names a group lists in [`NamedUsage::includes`].
pub(crate) const MAX_INCLUDED_WEBSITES: usize = 20;

/// The words for every program and website in `connections`, each name once. A program the
/// directory does not know gets what its file says about itself, when that is known. A name that
/// nothing is known about is left out.
pub fn connection_about(connections: &[Connection], files: &ProgramFiles) -> ConnectionAbout {
    let websites = connections
        .iter()
        .filter(|connection| connection.remote_kind == RemoteKind::Website)
        .map(|connection| connection.remote_name.as_str());
    about_names(
        connections
            .iter()
            .map(|connection| connection.program.as_str()),
        websites,
        files,
    )
}

/// The words for these programs and websites, each name once. A name that nothing is known
/// about is left out.
pub fn about_names<'a>(
    programs: impl Iterator<Item = &'a str>,
    websites: impl Iterator<Item = &'a str>,
    files: &ProgramFiles,
) -> ConnectionAbout {
    let mut about = ConnectionAbout::default();
    for program in programs {
        if !about.programs.contains_key(program)
            && let Some(found) = files.about(program)
        {
            about.programs.insert(program.to_owned(), found);
        }
    }
    for website in websites {
        if !about.websites.contains_key(website)
            && let Some(found) = about_website(website)
        {
            about.websites.insert(website.to_owned(), found);
        }
    }
    about
}

/// Biggest first, then by name.
fn biggest_first(a: &NamedUsage, b: &NamedUsage) -> std::cmp::Ordering {
    let total = |usage: &NamedUsage| usage.received_bytes.saturating_add(usage.sent_bytes);
    total(b).cmp(&total(a)).then_with(|| a.name.cmp(&b.name))
}

/// The words for a name that the directory does not know but a block list that is switched on
/// holds (ADR-046).
fn block_list_about(name: &str) -> About {
    About {
        title: name.to_owned(),
        category: Some(ServiceCategory::Ads),
        explanation: Some(
            "This name is on a list of ads and trackers that you switched on. Programs and websites use it to show ads or to count visitors."
                .to_owned(),
        ),
        made_by: None,
        source: AboutSource::BlockList,
    }
}

/// Adds the block list words to the websites of `about` that nothing is known about, when
/// `listed` says a switched-on list holds them. What the directory knows is never replaced.
pub fn mark_listed<'a>(
    about: &mut ConnectionAbout,
    websites: impl Iterator<Item = &'a str>,
    listed: &dyn Fn(&str) -> bool,
) {
    for website in websites {
        if !about.websites.contains_key(website) && listed(website) {
            about
                .websites
                .insert(website.to_owned(), block_list_about(website));
        }
    }
}

/// What puts websites in one row.
#[derive(PartialEq, Eq, Hash)]
enum GroupKey {
    /// Names of one service in the directory.
    Service(&'static str),
    /// Names of one owner (the registrable domain) that the directory does not know.
    Domain(String),
}

/// One row while websites are put together.
struct Group {
    usage: NamedUsage,
    /// The domain that names an unknown group, when it has more than one website.
    domain: Option<String>,
    members: usize,
    /// Whether every website in the group is on a block list.
    all_listed: bool,
    known: bool,
}

/// Puts websites together, biggest first. The websites of one service in the directory become
/// the service, so dozens of video servers become `YouTube`. Unknown websites that share an owner
/// (`a.example.com`, `b.example.com`) become `example.com` (ADR-046). A group carries the words
/// of its service and lists up to [`MAX_INCLUDED_WEBSITES`] of the names it counts, biggest
/// first. A website that nothing is known about stays as it is, and so does a group of one.
/// `listed` says whether a block list that is switched on holds a name: an unknown website or
/// group where all of them are listed is called ads or tracking.
pub fn group_websites(
    mut websites: Vec<NamedUsage>,
    listed: &dyn Fn(&str) -> bool,
) -> Vec<NamedUsage> {
    websites.sort_by(biggest_first);
    let mut groups: Vec<Group> = Vec::new();
    let mut places: HashMap<GroupKey, usize> = HashMap::new();
    for website in websites {
        let service = self::website(&website.name);
        let domain = match service {
            Some(_) => None,
            None => registrable_domain(&website.name).map(str::to_owned),
        };
        let key = match (service, &domain) {
            (Some(service), _) => Some(GroupKey::Service(service.id)),
            (None, Some(domain)) => Some(GroupKey::Domain(domain.clone())),
            (None, None) => None,
        };
        let is_listed = service.is_none() && listed(&website.name);
        let new_group = |name: String, about: Option<About>| Group {
            usage: NamedUsage {
                name,
                received_bytes: 0,
                sent_bytes: 0,
                about,
                includes: Vec::new(),
            },
            domain: domain.clone(),
            members: 0,
            all_listed: true,
            known: service.is_some(),
        };
        let existing = key.as_ref().and_then(|key| places.get(key).copied());
        let place = existing.unwrap_or_else(|| {
            groups.push(match service {
                Some(service) => new_group(service.title.to_owned(), Some(service.about())),
                None => new_group(website.name.clone(), None),
            });
            let place = groups.len() - 1;
            if let Some(key) = key {
                places.insert(key, place);
            }
            place
        });
        if let Some(group) = groups.get_mut(place) {
            group.members += 1;
            group.all_listed &= is_listed;
            group.usage.received_bytes = group
                .usage
                .received_bytes
                .saturating_add(website.received_bytes);
            group.usage.sent_bytes = group.usage.sent_bytes.saturating_add(website.sent_bytes);
            // A group of one unknown website lists nothing, and `finish` clears it.
            if group.usage.includes.len() < MAX_INCLUDED_WEBSITES {
                group.usage.includes.push(website.name);
            }
        }
    }
    let mut grouped: Vec<NamedUsage> = groups.into_iter().map(finish).collect();
    grouped.sort_by(biggest_first);
    grouped
}

/// The row as people see it.
fn finish(mut group: Group) -> NamedUsage {
    if group.known {
        return group.usage;
    }
    if group.members == 1 {
        group.usage.includes.clear();
    } else if let Some(domain) = group.domain {
        group.usage.name = domain;
    }
    if group.all_listed {
        group.usage.about = Some(block_list_about(&group.usage.name));
    }
    group.usage
}

/// What the names were for: bytes added up by the kind in their words, biggest first. A name with
/// no words, or words that name no kind (a program that describes itself), is left out.
pub fn kinds_of(items: &[NamedUsage]) -> Vec<KindUsage> {
    let mut kinds: Vec<KindUsage> = Vec::new();
    for item in items {
        let Some(category) = item.about.as_ref().and_then(|about| about.category) else {
            continue;
        };
        match kinds.iter_mut().find(|kind| kind.category == category) {
            Some(kind) => {
                kind.received_bytes = kind.received_bytes.saturating_add(item.received_bytes);
                kind.sent_bytes = kind.sent_bytes.saturating_add(item.sent_bytes);
            }
            None => kinds.push(KindUsage {
                category,
                received_bytes: item.received_bytes,
                sent_bytes: item.sent_bytes,
            }),
        }
    }
    kinds
        .sort_by_key(|kind| std::cmp::Reverse(kind.received_bytes.saturating_add(kind.sent_bytes)));
    kinds
}

/// The three data files, read once.
struct Directory {
    services: Vec<Service>,
    /// Service id to its place in `services`.
    by_id: HashMap<&'static str, usize>,
    /// Lower-case file name to the place of its service.
    programs: HashMap<String, usize>,
    /// Lower-case ending of a website name to the place of its service.
    websites: HashMap<String, usize>,
}

static DIRECTORY: LazyLock<Directory> = LazyLock::new(Directory::load);

impl Directory {
    /// Reads the built-in data. A line that cannot be read is skipped (a test makes sure there
    /// is none), and the first of two equal keys wins.
    fn load() -> Self {
        let services = parse_services(SERVICE_DATA).rows;
        let mut by_id = HashMap::new();
        for (index, service) in services.iter().enumerate() {
            by_id.entry(service.id).or_insert(index);
        }
        let mut programs = HashMap::new();
        for (name, id) in parse_pairs(PROGRAM_DATA).rows {
            if let Some(index) = by_id.get(id) {
                programs.entry(name.to_lowercase()).or_insert(*index);
            }
        }
        let mut websites = HashMap::new();
        for (ending, id) in parse_pairs(WEBSITE_DATA).rows {
            if let Some(index) = by_id.get(id) {
                websites.entry(ending.to_lowercase()).or_insert(*index);
            }
        }
        Self {
            services,
            by_id,
            programs,
            websites,
        }
    }
}

/// What a data file held. `bad_lines` has the numbers (from 1) of the lines that could not be
/// read.
struct Parsed<T> {
    rows: Vec<T>,
    bad_lines: Vec<usize>,
}

/// The lines that hold data, with their numbers: not empty and not a comment.
fn data_lines(text: &'static str) -> impl Iterator<Item = (usize, &'static str)> {
    text.lines()
        .enumerate()
        .map(|(index, line)| (index + 1, line))
        .filter(|(_, line)| !line.trim().is_empty() && !line.starts_with('#'))
}

fn parse_services(text: &'static str) -> Parsed<Service> {
    let mut parsed = Parsed {
        rows: Vec::new(),
        bad_lines: Vec::new(),
    };
    for (number, line) in data_lines(text) {
        match parse_service(line) {
            Some(service) => parsed.rows.push(service),
            None => parsed.bad_lines.push(number),
        }
    }
    parsed
}

fn parse_service(line: &'static str) -> Option<Service> {
    let mut fields = line.split('\t').map(str::trim);
    let id = fields.next()?;
    let category = category_from(fields.next()?)?;
    let made_by = fields.next()?;
    let title = fields.next()?;
    let explanation = fields.next()?;
    if fields.next().is_some() || id.is_empty() || title.is_empty() || explanation.is_empty() {
        return None;
    }
    Some(Service {
        id,
        category,
        made_by: (!made_by.is_empty()).then_some(made_by),
        title,
        explanation,
    })
}

/// `key<TAB>service id` lines.
fn parse_pairs(text: &'static str) -> Parsed<(&'static str, &'static str)> {
    let mut parsed = Parsed {
        rows: Vec::new(),
        bad_lines: Vec::new(),
    };
    for (number, line) in data_lines(text) {
        match line.split_once('\t') {
            Some((key, id))
                if !key.trim().is_empty() && !id.trim().is_empty() && !id.contains('\t') =>
            {
                parsed.rows.push((key.trim(), id.trim()));
            }
            _ => parsed.bad_lines.push(number),
        }
    }
    parsed
}

fn category_from(name: &str) -> Option<ServiceCategory> {
    Some(match name {
        "browser" => ServiceCategory::Browser,
        "windows" => ServiceCategory::Windows,
        "updates" => ServiceCategory::Updates,
        "security" => ServiceCategory::Security,
        "cloudStorage" => ServiceCategory::CloudStorage,
        "chat" => ServiceCategory::Chat,
        "streaming" => ServiceCategory::Streaming,
        "games" => ServiceCategory::Games,
        "office" => ServiceCategory::Office,
        "social" => ServiceCategory::Social,
        "shopping" => ServiceCategory::Shopping,
        "search" => ServiceCategory::Search,
        "ads" => ServiceCategory::Ads,
        "cdn" => ServiceCategory::Cdn,
        "cloud" => ServiceCategory::Cloud,
        "devices" => ServiceCategory::Devices,
        "developer" => ServiceCategory::Developer,
        "other" => ServiceCategory::Other,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// File names that many different programs share. Listing one would put a wrong
    /// explanation on a program SpiderRed knows nothing about.
    const GENERIC_FILE_NAMES: [&str; 20] = [
        "setup",
        "install",
        "installer",
        "uninstall",
        "update",
        "updater",
        "launcher",
        "helper",
        "service",
        "agent",
        "host",
        "client",
        "server",
        "app",
        "main",
        "start",
        "run",
        "daemon",
        "bootstrap",
        "patcher",
    ];

    /// Words that frighten people. The copy rules (CLAUDE.md section 9) say to leave them out.
    const FEAR_WORDS: [&str; 7] = [
        "threat",
        "attack",
        "dangerous",
        "malicious",
        "hacker",
        "danger",
        "warning",
    ];

    #[test]
    fn finds_a_program_by_its_file_name_in_any_case() {
        let edge = program("msedge").expect("known");
        assert_eq!(edge.title, "Microsoft Edge");
        assert_eq!(program("MSEdge"), Some(edge));
        let update = program("MicrosoftEdgeUpdate").expect("known");
        assert_eq!(update.title, "Microsoft Edge Update");
        assert_eq!(update.category, ServiceCategory::Updates);
    }

    #[test]
    fn finds_nothing_for_an_unknown_program() {
        assert_eq!(program("my-own-tool"), None);
        assert_eq!(program(""), None);
    }

    #[test]
    fn describes_the_windows_system_and_protected_labels() {
        assert_eq!(program(SYSTEM_PROGRAM).expect("known").id, SYSTEM_ID);
        assert_eq!(program(PROTECTED_PROGRAM).expect("known").id, PROTECTED_ID);
        assert_eq!(program(UNKNOWN_PROGRAM).expect("known").id, UNKNOWN_ID);
        // The titles are the names the UI already shows.
        assert_eq!(
            program(PROTECTED_PROGRAM).expect("known").title,
            PROTECTED_PROGRAM
        );
    }

    #[test]
    fn finds_a_website_by_the_longest_known_ending() {
        assert_eq!(website("www.youtube.com").expect("known").id, "youtube");
        assert_eq!(
            website("rr3---sn-abc.googlevideo.com").expect("known").id,
            "youtube"
        );
        // `google.com` is Google, but a longer ending can name something more exact.
        assert_eq!(
            website("www.google.com").expect("known").id,
            "google-services"
        );
        assert_eq!(
            website("teams.microsoft.com").expect("known").id,
            "microsoft-teams"
        );
        assert_eq!(
            website("login.microsoft.com").expect("known").id,
            "microsoft-services"
        );
    }

    #[test]
    fn does_not_call_what_people_host_or_share_by_the_name_of_the_company() {
        // A page that somebody publishes is not GitHub, and a picture from an album is not a search.
        assert_eq!(
            website("someone.github.io").expect("known").id,
            "github-pages"
        );
        assert_eq!(website("github.com").expect("known").id, "github");
        assert_eq!(
            website("lh3.googleusercontent.com").expect("known").id,
            "google-user-content"
        );
        assert_eq!(
            website("www.google.com").expect("known").id,
            "google-services"
        );
    }

    #[test]
    fn matches_endings_only_at_a_dot() {
        assert_eq!(website("notyoutube.com"), None);
        assert_eq!(website("youtube.com.example.org"), None);
        assert_eq!(website("com"), None);
        assert_eq!(website(""), None);
    }

    #[test]
    fn ignores_case_and_a_trailing_dot() {
        assert_eq!(website("WWW.YouTube.COM.").expect("known").id, "youtube");
    }

    #[test]
    fn carries_the_words_for_the_ui() {
        let about = about_program("MicrosoftEdgeUpdate").expect("known");
        assert_eq!(about.title, "Microsoft Edge Update");
        assert_eq!(about.category, Some(ServiceCategory::Updates));
        assert_eq!(about.made_by.as_deref(), Some("Microsoft"));
        assert_eq!(about.source, AboutSource::Directory);
        assert!(about.explanation.is_some_and(|text| text.ends_with('.')));
        assert_eq!(
            about_website("a.akamaiedge.net").expect("known").title,
            "Akamai"
        );
        assert_eq!(about_website("example.org"), None);
    }

    #[test]
    fn every_data_line_is_valid() {
        assert_eq!(parse_services(SERVICE_DATA).bad_lines, Vec::<usize>::new());
        assert_eq!(parse_pairs(PROGRAM_DATA).bad_lines, Vec::<usize>::new());
        assert_eq!(parse_pairs(WEBSITE_DATA).bad_lines, Vec::<usize>::new());
    }

    #[test]
    fn ids_file_names_and_endings_are_unique_and_lowercase() {
        let services = parse_services(SERVICE_DATA).rows;
        let ids: Vec<&str> = services.iter().map(|service| service.id).collect();
        assert_eq!(unique(&ids).len(), ids.len(), "duplicate service id");
        for id in &ids {
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                    && !id.starts_with('-')
                    && !id.ends_with('-'),
                "bad id: {id}"
            );
        }

        let programs = parse_pairs(PROGRAM_DATA).rows;
        let names: Vec<&str> = programs.iter().map(|(name, _)| *name).collect();
        assert_eq!(unique(&names).len(), names.len(), "duplicate file name");
        for name in &names {
            assert_eq!(*name, name.to_lowercase(), "file name not lower case");
        }

        let websites = parse_pairs(WEBSITE_DATA).rows;
        let endings: Vec<&str> = websites.iter().map(|(ending, _)| *ending).collect();
        assert_eq!(unique(&endings).len(), endings.len(), "duplicate ending");
        for ending in &endings {
            assert!(
                ending
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.'),
                "bad ending: {ending}"
            );
            // A whole top-level domain (`com`) is never a website.
            assert!(ending.contains('.'), "ending is not a site: {ending}");
            assert!(
                !ending.starts_with('.') && !ending.ends_with('.'),
                "{ending}"
            );
        }
    }

    #[test]
    fn every_reference_exists_and_every_service_is_used() {
        let services = parse_services(SERVICE_DATA).rows;
        let known: HashSet<&str> = services.iter().map(|service| service.id).collect();
        let mut used: HashSet<&str> = HashSet::from([SYSTEM_ID, PROTECTED_ID, UNKNOWN_ID]);
        for (key, id) in parse_pairs(PROGRAM_DATA)
            .rows
            .into_iter()
            .chain(parse_pairs(WEBSITE_DATA).rows)
        {
            assert!(
                known.contains(id),
                "{key} points at the unknown service {id}"
            );
            used.insert(id);
        }
        for service in &services {
            assert!(used.contains(service.id), "{} is never used", service.id);
        }
        for id in [SYSTEM_ID, PROTECTED_ID, UNKNOWN_ID] {
            assert!(known.contains(id), "missing the service {id}");
        }
    }

    #[test]
    fn texts_are_short_plain_and_end_with_a_period() {
        for service in parse_services(SERVICE_DATA).rows {
            let id = service.id;
            assert!(service.title.chars().count() <= 40, "{id}: title too long");
            assert!(
                service
                    .made_by
                    .is_none_or(|name| name.chars().count() <= 40),
                "{id}: maker too long"
            );
            let text = service.explanation;
            assert!(text.chars().count() <= 200, "{id}: explanation too long");
            assert!(
                text.ends_with('.'),
                "{id}: explanation must end with a period"
            );
            assert!(
                text.split(". ").count() <= 2,
                "{id}: more than two sentences"
            );
            let all = format!("{} {text}", service.title).to_lowercase();
            for word in FEAR_WORDS {
                assert!(!all.contains(word), "{id}: uses the word {word}");
            }
        }
    }

    #[test]
    fn leaves_out_generic_file_names() {
        for (name, _) in parse_pairs(PROGRAM_DATA).rows {
            assert!(
                !GENERIC_FILE_NAMES.contains(&name),
                "{name} is shared by many programs"
            );
        }
    }

    fn unique<'a>(items: &[&'a str]) -> HashSet<&'a str> {
        items.iter().copied().collect()
    }

    fn connection(program: &str, kind: RemoteKind, remote: &str) -> Connection {
        Connection {
            program: program.to_owned(),
            process_id: 1,
            local_address: "192.168.1.2".to_owned(),
            local_port: 50_000,
            remote_address: "93.184.216.34".to_owned(),
            remote_port: 443,
            remote_kind: kind,
            remote_name: remote.to_owned(),
            service: None,
        }
    }

    fn never_listed(_: &str) -> bool {
        false
    }

    fn usage(name: &str, received: u64, sent: u64) -> NamedUsage {
        NamedUsage {
            name: name.to_owned(),
            received_bytes: received,
            sent_bytes: sent,
            about: None,
            includes: Vec::new(),
        }
    }

    #[test]
    fn explains_each_known_name_of_the_connections_once() {
        let connections = [
            connection("msedge", RemoteKind::Website, "www.youtube.com"),
            connection("msedge", RemoteKind::Website, "www.youtube.com"),
            connection("msedge", RemoteKind::Website, "unknown.example"),
            connection("hellotool", RemoteKind::Internet, "Internet"),
            connection("msedge", RemoteKind::Device, "youtube.com"),
        ];
        let about = connection_about(&connections, &ProgramFiles::default());

        assert_eq!(
            about.programs.keys().collect::<Vec<_>>(),
            ["msedge"],
            "hellotool is unknown"
        );
        assert_eq!(
            about.websites.keys().collect::<Vec<_>>(),
            ["www.youtube.com"],
            "a device that happens to be named like a website is not a website"
        );
        assert_eq!(
            about
                .websites
                .get("www.youtube.com")
                .map(|a| a.title.as_str()),
            Some("YouTube")
        );
    }

    #[test]
    fn explains_an_unlisted_program_with_what_its_file_says() {
        let mut files = ProgramFiles::default();
        files.record(&crate::net_source::ProgramFile {
            program: "hellotool".to_owned(),
            description: Some("Hello Greeter".to_owned()),
            company: Some("Example Ltd".to_owned()),
        });
        let about = connection_about(
            &[connection("hellotool", RemoteKind::Internet, "Internet")],
            &files,
        );
        let found = about.programs.get("hellotool").unwrap();
        assert_eq!(found.title, "Hello Greeter");
        assert_eq!(found.source, AboutSource::ProgramFile);
        assert_eq!(found.category, None);
    }

    #[test]
    fn puts_the_websites_of_one_service_together() {
        let grouped = group_websites(
            vec![
                usage("rr3---sn-abc.googlevideo.com", 9_000, 100),
                usage("www.youtube.com", 500, 50),
                usage("i.ytimg.com", 300, 0),
                usage("example.org", 2_000, 0),
            ],
            &never_listed,
        );

        let names: Vec<&str> = grouped.iter().map(|usage| usage.name.as_str()).collect();
        assert_eq!(names, ["YouTube", "example.org"]);
        let youtube = grouped.first().unwrap();
        assert_eq!((youtube.received_bytes, youtube.sent_bytes), (9_800, 150));
        assert_eq!(
            youtube.includes,
            [
                "rr3---sn-abc.googlevideo.com",
                "www.youtube.com",
                "i.ytimg.com"
            ],
            "biggest first"
        );
        assert_eq!(
            youtube.about.as_ref().map(|a| a.source),
            Some(AboutSource::Directory)
        );
        let other = grouped.get(1).unwrap();
        assert_eq!(other.about, None);
        assert!(other.includes.is_empty());
    }

    #[test]
    fn keeps_the_biggest_and_lists_a_limited_number_of_names() {
        let mut websites: Vec<NamedUsage> = (0..30)
            .map(|number| usage(&format!("v{number}.googlevideo.com"), 1_000 + number, 0))
            .collect();
        websites.push(usage("a.example", 10, 0));
        websites.push(usage("b.example", 20, 0));
        websites.push(usage("c.example", 30, 0));

        let mut grouped = group_websites(websites, &never_listed);
        grouped.truncate(2);
        let names: Vec<&str> = grouped.iter().map(|usage| usage.name.as_str()).collect();
        assert_eq!(names, ["YouTube", "c.example"]);
        let youtube = grouped.first().unwrap();
        assert_eq!(youtube.includes.len(), MAX_INCLUDED_WEBSITES);
        assert_eq!(
            youtube.received_bytes,
            (0..30).map(|number| 1_000 + number).sum::<u64>(),
            "the total counts every name, listed or not"
        );
    }

    #[test]
    fn puts_unknown_websites_of_one_owner_together() {
        let grouped = group_websites(
            vec![
                usage("a.cdn.example.com", 300, 10),
                usage("b.cdn.example.com", 200, 0),
                usage("www.example.com", 100, 0),
                usage("x.other.org", 50, 0),
            ],
            &never_listed,
        );

        let names: Vec<&str> = grouped.iter().map(|usage| usage.name.as_str()).collect();
        assert_eq!(names, ["example.com", "x.other.org"]);
        let owner = grouped.first().unwrap();
        assert_eq!((owner.received_bytes, owner.sent_bytes), (600, 10));
        assert_eq!(
            owner.includes,
            ["a.cdn.example.com", "b.cdn.example.com", "www.example.com"]
        );
        assert_eq!(owner.about, None, "nothing is known about the owner");
        let alone = grouped.get(1).unwrap();
        assert!(alone.includes.is_empty(), "one website is not a group");
    }

    #[test]
    fn does_not_put_websites_together_across_a_public_suffix() {
        let grouped = group_websites(
            vec![usage("a.co.uk", 10, 0), usage("b.co.uk", 20, 0)],
            &never_listed,
        );
        let names: Vec<&str> = grouped.iter().map(|usage| usage.name.as_str()).collect();
        assert_eq!(names, ["b.co.uk", "a.co.uk"]);
    }

    #[test]
    fn keeps_a_name_with_no_owner_as_it_is() {
        let grouped = group_websites(
            vec![usage("printer", 10, 0), usage("co.uk", 20, 0)],
            &never_listed,
        );
        assert_eq!(grouped.len(), 2);
        assert!(grouped.iter().all(|usage| usage.includes.is_empty()));
    }

    #[test]
    fn calls_unknown_websites_ads_when_a_list_holds_all_of_them() {
        let listed = |name: &str| name.ends_with("tracker.test") || name == "solo.example.net";
        let grouped = group_websites(
            vec![
                usage("a.tracker.test", 30, 0),
                usage("b.tracker.test", 20, 0),
                usage("solo.example.net", 15, 0),
                usage("ads.example.com", 10, 0),
                usage("www.example.com", 9, 0),
            ],
            &listed,
        );

        let by_name = |name: &str| grouped.iter().find(|usage| usage.name == name).unwrap();
        let group = by_name("tracker.test");
        let words = group.about.as_ref().unwrap();
        assert_eq!(words.source, AboutSource::BlockList);
        assert_eq!(words.category, Some(ServiceCategory::Ads));
        assert_eq!(words.title, "tracker.test");

        let solo = by_name("solo.example.net");
        assert_eq!(solo.about.as_ref().unwrap().source, AboutSource::BlockList);
        assert_eq!(solo.about.as_ref().unwrap().title, "solo.example.net");

        let mixed = by_name("example.com");
        assert_eq!(
            mixed.about, None,
            "one name that is not listed spoils the group"
        );
    }

    #[test]
    fn leaves_the_words_of_the_directory_when_a_list_holds_the_name_too() {
        let grouped = group_websites(vec![usage("stats.g.doubleclick.net", 5, 0)], &|_| true);
        let words = grouped.first().unwrap().about.as_ref().unwrap();
        assert_eq!(words.source, AboutSource::Directory);
        assert_eq!(words.title, "Google ads and statistics");
    }

    #[test]
    fn marks_only_the_unknown_listed_websites_of_the_connections() {
        let mut about = ConnectionAbout::default();
        about.websites.insert(
            "www.youtube.com".to_owned(),
            about_website("www.youtube.com").unwrap(),
        );
        let websites = ["www.youtube.com", "ads.example.net", "news.example.net"];
        mark_listed(&mut about, websites.into_iter(), &|name| {
            name != "news.example.net"
        });

        assert_eq!(
            about.websites["www.youtube.com"].source,
            AboutSource::Directory
        );
        assert_eq!(
            about.websites["ads.example.net"].source,
            AboutSource::BlockList
        );
        assert!(!about.websites.contains_key("news.example.net"));
    }

    #[test]
    fn adds_up_what_the_names_were_for_and_leaves_out_what_has_no_kind() {
        let words = |category: Option<ServiceCategory>| About {
            title: "x".to_owned(),
            category,
            explanation: None,
            made_by: None,
            source: AboutSource::Directory,
        };
        let item = |received: u64, sent: u64, category: Option<ServiceCategory>| NamedUsage {
            name: "n".to_owned(),
            received_bytes: received,
            sent_bytes: sent,
            about: Some(words(category)),
            includes: Vec::new(),
        };
        let mut unknown = item(900, 0, None);
        unknown.about = None;
        let kinds = kinds_of(&[
            item(100, 5, Some(ServiceCategory::Updates)),
            item(300, 0, Some(ServiceCategory::Streaming)),
            item(250, 50, Some(ServiceCategory::Streaming)),
            item(900, 0, None),
            unknown,
        ]);

        assert_eq!(
            kinds,
            [
                KindUsage {
                    category: ServiceCategory::Streaming,
                    received_bytes: 550,
                    sent_bytes: 50
                },
                KindUsage {
                    category: ServiceCategory::Updates,
                    received_bytes: 100,
                    sent_bytes: 5
                },
            ]
        );
        assert!(kinds_of(&[]).is_empty());
    }
}
