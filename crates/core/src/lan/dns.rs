//! The DNS wire format (RFC 1035), as far as mDNS (RFC 6762), DNS-SD (RFC 6763) and reverse
//! lookups need it.

use std::net::Ipv4Addr;

const HEADER_LEN: usize = 12;
/// Longest name on the wire, including length bytes (RFC 1035).
const MAX_NAME_BYTES: usize = 255;
const MAX_LABEL_BYTES: usize = 63;
/// How many compression pointers one name may follow. Stops pointer loops.
const MAX_POINTER_JUMPS: usize = 16;
/// Records read from one message. Anything after that is ignored.
const MAX_RECORDS: usize = 256;
const MAX_TXT_ENTRIES: usize = 32;
/// The "unicast response wanted" bit in the class field of an mDNS question.
const UNICAST_BIT: u16 = 0x8000;
const CLASS_IN: u16 = 1;

/// The record types SpiderRed asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryType {
    /// IPv4 address.
    A,
    /// Pointer: a service type to its instances, or an address to a name.
    Ptr,
    /// Key and value pairs describing a service.
    Txt,
    /// Host and port of a service.
    Srv,
}

impl QueryType {
    const fn code(self) -> u16 {
        match self {
            Self::A => 1,
            Self::Ptr => 12,
            Self::Txt => 16,
            Self::Srv => 33,
        }
    }
}

/// A domain name as its labels. Labels may contain dots and spaces (DNS-SD instance names do).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Name {
    labels: Vec<String>,
}

impl Name {
    /// Builds a name from its labels.
    #[cfg(test)]
    pub(crate) fn from_labels<I, S>(labels: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            labels: labels.into_iter().map(Into::into).collect(),
        }
    }

    /// The labels, left to right.
    pub fn labels(&self) -> &[String] {
        &self.labels
    }

    /// The first label, for example the instance name of `Living room._googlecast._tcp.local`.
    pub(crate) fn first_label(&self) -> Option<&str> {
        self.labels.first().map(String::as_str)
    }

    /// The labels joined with dots.
    pub fn text(&self) -> String {
        self.labels.join(".")
    }

    /// Whether the name ends with `suffix` (labels separated by dots), ignoring case.
    pub fn ends_with(&self, suffix: &str) -> bool {
        let wanted: Vec<&str> = suffix.split('.').collect();
        let Some(start) = self.labels.len().checked_sub(wanted.len()) else {
            return false;
        };
        self.labels
            .iter()
            .skip(start)
            .zip(&wanted)
            .all(|(label, want)| label.eq_ignore_ascii_case(want))
    }

    /// Whether the name is exactly `text` (labels separated by dots), ignoring case.
    pub fn is(&self, text: &str) -> bool {
        self.labels.len() == text.split('.').count() && self.ends_with(text)
    }

    /// The name without its first label.
    #[must_use]
    pub fn parent(&self) -> Self {
        Self {
            labels: self.labels.iter().skip(1).cloned().collect(),
        }
    }
}

/// What a record says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordData {
    /// An IPv4 address.
    A(Ipv4Addr),
    /// A pointer to another name.
    Ptr(Name),
    /// A service's host and port.
    Srv {
        /// The host that runs the service.
        target: Name,
        /// The port.
        port: u16,
    },
    /// A service's properties. Keys are lowercase.
    Txt(Vec<(String, String)>),
    /// Any other record type. Ignored.
    Other,
}

/// One resource record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The name the record is about.
    pub name: Name,
    /// What it says.
    pub data: RecordData,
}

/// One question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The name asked about.
    pub name: Name,
    /// The record type asked for, as its number.
    pub kind: u16,
}

/// A parsed DNS message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Query id.
    pub id: u16,
    /// This is an answer, not a question.
    pub is_response: bool,
    /// The questions.
    pub questions: Vec<Question>,
    /// Answer, authority and additional records together.
    pub records: Vec<Record>,
}

/// The name that holds the PTR records of an address: `4.3.2.1.in-addr.arpa` for `1.2.3.4`.
pub fn reverse_name(ip: Ipv4Addr) -> String {
    let [a, b, c, d] = ip.octets();
    format!("{d}.{c}.{b}.{a}.in-addr.arpa")
}

/// Builds a query for one name. With `unicast_response` the mDNS "QU" bit is set, which asks
/// devices to answer this PC directly instead of the whole network.
///
/// `None` when `name` is empty, has an empty label or a label longer than 63 bytes, or is longer
/// than 255 bytes.
pub fn build_query(
    id: u16,
    name: &str,
    kind: QueryType,
    unicast_response: bool,
) -> Option<Vec<u8>> {
    let mut packet = Vec::with_capacity(HEADER_LEN + name.len() + 6);
    packet.extend_from_slice(&id.to_be_bytes());
    packet.extend_from_slice(&[0, 0]); // flags: a standard query
    packet.extend_from_slice(&1u16.to_be_bytes()); // one question
    packet.extend_from_slice(&[0; 6]); // no other sections

    let mut wire_len = 1; // the final zero byte
    for label in name.trim_end_matches('.').split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() || bytes.len() > MAX_LABEL_BYTES {
            return None;
        }
        wire_len += bytes.len() + 1;
        if wire_len > MAX_NAME_BYTES {
            return None;
        }
        packet.push(u8::try_from(bytes.len()).ok()?);
        packet.extend_from_slice(bytes);
    }
    packet.push(0);
    packet.extend_from_slice(&kind.code().to_be_bytes());
    let class = if unicast_response {
        CLASS_IN | UNICAST_BIT
    } else {
        CLASS_IN
    };
    packet.extend_from_slice(&class.to_be_bytes());
    Some(packet)
}

/// Parses a message. `None` when it is too short or broken before its first record.
///
/// A record that cannot be read ends the parse; the records before it are kept.
pub fn parse_message(bytes: &[u8]) -> Option<Message> {
    if bytes.len() < HEADER_LEN {
        return None;
    }
    let id = u16_at(bytes, 0)?;
    let flags = u16_at(bytes, 2)?;
    let question_count = usize::from(u16_at(bytes, 4)?);
    let record_count = [6, 8, 10]
        .into_iter()
        .map(|at| u16_at(bytes, at).map_or(0, usize::from))
        .sum::<usize>()
        .min(MAX_RECORDS);

    let mut position = HEADER_LEN;
    let mut questions = Vec::new();
    for _ in 0..question_count.min(MAX_RECORDS) {
        let (name, next) = read_name(bytes, position)?;
        let kind = u16_at(bytes, next)?;
        position = next.checked_add(4)?;
        questions.push(Question { name, kind });
    }

    let mut records = Vec::new();
    for _ in 0..record_count {
        let Some((record, next)) = read_record(bytes, position) else {
            break;
        };
        records.push(record);
        position = next;
    }
    Some(Message {
        id,
        is_response: flags & 0x8000 != 0,
        questions,
        records,
    })
}

/// The fixed 12-byte start of a DNS message (RFC 1035, section 4.1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Query id.
    pub id: u16,
    /// This is an answer, not a question.
    pub is_response: bool,
    /// The kind of query. 0 is a standard query.
    pub opcode: u8,
    /// The answer did not fit and was cut. The asker should try again over TCP.
    pub truncated: bool,
    /// The asker wants the server to look the name up for it.
    pub recursion_desired: bool,
    /// The answer code. 0 is no error, 2 is a server failure.
    pub rcode: u8,
    /// How many questions follow.
    pub question_count: u16,
}

/// Reads the header. `None` when the message is shorter than 12 bytes.
pub fn parse_header(bytes: &[u8]) -> Option<Header> {
    if bytes.len() < HEADER_LEN {
        return None;
    }
    let flags = u16_at(bytes, 2)?;
    Some(Header {
        id: u16_at(bytes, 0)?,
        is_response: flags & 0x8000 != 0,
        opcode: u8::try_from((flags >> 11) & 0x0F).ok()?,
        truncated: flags & 0x0200 != 0,
        recursion_desired: flags & 0x0100 != 0,
        rcode: u8::try_from(flags & 0x000F).ok()?,
        question_count: u16_at(bytes, 4)?,
    })
}

/// The bytes of the first question (name, type and class), exactly as they are on the wire.
///
/// `None` when there is no question, when the name is compressed (a first question never is) or
/// when the message is cut off. Comparing these bytes tells whether an answer belongs to a query.
pub fn first_question(bytes: &[u8]) -> Option<&[u8]> {
    if parse_header(bytes)?.question_count == 0 {
        return None;
    }
    let mut at = HEADER_LEN;
    loop {
        let length = *bytes.get(at)?;
        if length == 0 {
            at = at.checked_add(1)?;
            break;
        }
        if length & 0xC0 != 0 {
            return None;
        }
        at = at.checked_add(1 + usize::from(length))?;
        if at - HEADER_LEN > MAX_NAME_BYTES {
            return None;
        }
    }
    bytes.get(HEADER_LEN..at.checked_add(4)?)
}

/// Replaces the query id in place. `false` when the message is shorter than 2 bytes.
pub fn set_id(bytes: &mut [u8], id: u16) -> bool {
    match bytes.get_mut(..2) {
        Some(start) => {
            start.copy_from_slice(&id.to_be_bytes());
            true
        }
        None => false,
    }
}

/// The answer "I could not do this" (RCODE 2) to a query: the same id, the question repeated,
/// no records. The asker then tries its backup name server instead of waiting.
///
/// `None` when `query` is not a query with exactly one plain question.
pub fn servfail_for(query: &[u8]) -> Option<Vec<u8>> {
    answer_without_records(query, RCODE_SERVFAIL)
}

/// The answer "this name does not exist" (RCODE 3) to a query. Same shape as [`servfail_for`].
pub fn nxdomain_for(query: &[u8]) -> Option<Vec<u8>> {
    answer_without_records(query, RCODE_NXDOMAIN)
}

const RCODE_SERVFAIL: u8 = 2;
const RCODE_NXDOMAIN: u8 = 3;

fn answer_without_records(query: &[u8], rcode: u8) -> Option<Vec<u8>> {
    let header = parse_header(query)?;
    if header.is_response || header.question_count != 1 {
        return None;
    }
    let question = first_question(query)?;
    let mut flags = 0x8000 | (u16::from(header.opcode) << 11) | 0x0080 | u16::from(rcode);
    if header.recursion_desired {
        flags |= 0x0100;
    }
    let opt = query_has_opt(query, question.len());
    let mut answer = Vec::with_capacity(HEADER_LEN + question.len() + OUR_OPT.len());
    answer.extend_from_slice(&header.id.to_be_bytes());
    answer.extend_from_slice(&flags.to_be_bytes());
    answer.extend_from_slice(&1u16.to_be_bytes());
    answer.extend_from_slice(&[0; 4]);
    answer.extend_from_slice(&u16::from(opt).to_be_bytes());
    answer.extend_from_slice(question);
    if opt {
        answer.extend_from_slice(&OUR_OPT);
    }
    Some(answer)
}

/// The OPT record (RFC 6891) that goes into an answer to a query that had one: no options, no
/// flags, and 1232 bytes as the size of a UDP message we take.
const OUR_OPT: [u8; 11] = [0, 0, 41, 0x04, 0xD0, 0, 0, 0, 0, 0, 0];

/// Whether a query carries an OPT record in its additional section. `question_len` is the length
/// of its one question. A resolver that sent one expects one back, and may count an answer
/// without one as a sign of a server that does not know EDNS.
fn query_has_opt(query: &[u8], question_len: usize) -> bool {
    let (Some(answers), Some(authority), Some(additional)) =
        (u16_at(query, 6), u16_at(query, 8), u16_at(query, 10))
    else {
        return false;
    };
    let before_additional = usize::from(answers) + usize::from(authority);
    let total = (before_additional + usize::from(additional)).min(MAX_RECORDS);
    let mut at = HEADER_LEN + question_len;
    for index in 0..total {
        let Some((_, next)) = read_name(query, at) else {
            return false;
        };
        let (Some(kind), Some(length)) = (u16_at(query, next), u16_at(query, next + 8)) else {
            return false;
        };
        if index >= before_additional && kind == TYPE_OPT {
            return true;
        }
        at = match (next + 10).checked_add(usize::from(length)) {
            Some(end) if end <= query.len() => end,
            _ => return false,
        };
    }
    false
}

/// The record type `OPT` (EDNS0 options).
const TYPE_OPT: u16 = 41;

/// The record type `AAAA` (an IPv6 address).
const TYPE_AAAA: u16 = 28;
/// How long a device may keep the answer for a blocked name, in seconds (ADR-032).
const BLOCKED_TTL_SECONDS: u32 = 60;

/// The answer to a lookup of a blocked name: `0.0.0.0` for an IPv4 address, `::` for
/// an IPv6 address and "no such record" for every other type. The same id, the question
/// repeated, a time to live of 60 seconds.
///
/// `None` when `query` is not a query with exactly one plain question; the caller then passes
/// the lookup on as if nothing was blocked.
pub fn blocked_answer(query: &[u8]) -> Option<Vec<u8>> {
    let header = parse_header(query)?;
    if header.is_response || header.opcode != 0 || header.question_count != 1 {
        return None;
    }
    let question = first_question(query)?;
    let tail = question.len().checked_sub(4)?;
    let kind = u16_at(question, tail)?;
    let class = u16_at(question, tail + 2)?;
    let address_len = match kind {
        1 if class == CLASS_IN => Some(4_u16),
        TYPE_AAAA if class == CLASS_IN => Some(16),
        _ => None,
    };

    let mut flags: u16 = 0x8000 | 0x0080;
    if header.recursion_desired {
        flags |= 0x0100;
    }
    let opt = query_has_opt(query, question.len());
    let mut answer = Vec::with_capacity(HEADER_LEN + question.len() + 12 + 16 + OUR_OPT.len());
    answer.extend_from_slice(&header.id.to_be_bytes());
    answer.extend_from_slice(&flags.to_be_bytes());
    answer.extend_from_slice(&1u16.to_be_bytes());
    answer.extend_from_slice(&u16::from(address_len.is_some()).to_be_bytes());
    answer.extend_from_slice(&[0; 2]);
    answer.extend_from_slice(&u16::from(opt).to_be_bytes());
    answer.extend_from_slice(question);
    if let Some(length) = address_len {
        // The name is a pointer to the one in the question, which starts at byte 12.
        answer.extend_from_slice(&0xC00C_u16.to_be_bytes());
        answer.extend_from_slice(&kind.to_be_bytes());
        answer.extend_from_slice(&CLASS_IN.to_be_bytes());
        answer.extend_from_slice(&BLOCKED_TTL_SECONDS.to_be_bytes());
        answer.extend_from_slice(&length.to_be_bytes());
        answer.resize(answer.len() + usize::from(length), 0);
    }
    if opt {
        answer.extend_from_slice(&OUR_OPT);
    }
    Some(answer)
}

/// The names that the CNAME records in the answer section of `reply` point to, in the order of
/// the answer. A name that cannot be read ends the walk; the ones before it are kept.
pub fn cname_targets(reply: &[u8]) -> Vec<String> {
    const TYPE_CNAME: u16 = 5;
    let (Some(questions), Some(answers)) = (u16_at(reply, 4), u16_at(reply, 6)) else {
        return Vec::new();
    };
    let mut position = HEADER_LEN;
    for _ in 0..usize::from(questions).min(MAX_RECORDS) {
        let Some((_, next)) = read_name(reply, position) else {
            return Vec::new();
        };
        let Some(after) = next.checked_add(4) else {
            return Vec::new();
        };
        position = after;
    }
    let mut targets = Vec::new();
    for _ in 0..usize::from(answers).min(MAX_RECORDS) {
        let Some((_, next)) = read_name(reply, position) else {
            break;
        };
        let (Some(kind), Some(length)) = (u16_at(reply, next), u16_at(reply, next + 8)) else {
            break;
        };
        let start = next + 10;
        let Some(end) = start
            .checked_add(usize::from(length))
            .filter(|end| *end <= reply.len())
        else {
            break;
        };
        if kind == TYPE_CNAME
            && let Some((target, _)) = read_name(reply, start)
        {
            targets.push(target.text());
        }
        position = end;
    }
    targets
}

fn read_record(bytes: &[u8], position: usize) -> Option<(Record, usize)> {
    let (name, next) = read_name(bytes, position)?;
    let kind = u16_at(bytes, next)?;
    let length = usize::from(u16_at(bytes, next.checked_add(8)?)?);
    let start = next.checked_add(10)?;
    let end = start.checked_add(length)?;
    let data = bytes.get(start..end)?;
    let data = match kind {
        1 => <[u8; 4]>::try_from(data)
            .ok()
            .map_or(RecordData::Other, |octets| RecordData::A(octets.into())),
        12 => {
            read_name(bytes, start).map_or(RecordData::Other, |(target, _)| RecordData::Ptr(target))
        }
        16 => RecordData::Txt(read_txt(data)),
        33 => read_srv(bytes, start, data).unwrap_or(RecordData::Other),
        _ => RecordData::Other,
    };
    Some((Record { name, data }, end))
}

fn read_srv(bytes: &[u8], start: usize, data: &[u8]) -> Option<RecordData> {
    // Priority and weight come first; they do not matter here.
    let port = u16_at(data, 4)?;
    let (target, _) = read_name(bytes, start.checked_add(6)?)?;
    Some(RecordData::Srv { target, port })
}

fn read_txt(data: &[u8]) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut rest = data;
    while let Some((&length, tail)) = rest.split_first() {
        let length = usize::from(length);
        let (Some(entry), Some(next)) = (tail.get(..length), tail.get(length..)) else {
            break;
        };
        rest = next;
        let text = String::from_utf8_lossy(entry);
        let (key, value) = text.split_once('=').unwrap_or((&text, ""));
        if !key.is_empty() && entries.len() < MAX_TXT_ENTRIES {
            entries.push((key.to_ascii_lowercase(), value.to_owned()));
        }
    }
    entries
}

/// Reads a possibly compressed name that starts at `start`. Returns the name and the position
/// right after it in the message (not after the place a pointer led to).
fn read_name(bytes: &[u8], start: usize) -> Option<(Name, usize)> {
    let mut labels = Vec::new();
    let mut position = start;
    let mut after = None;
    let mut jumps = 0;
    let mut wire_len = 1;
    loop {
        let length = *bytes.get(position)?;
        match length {
            0 => {
                let end = match after {
                    Some(end) => end,
                    None => position.checked_add(1)?,
                };
                return Some((Name { labels }, end));
            }
            l if l & 0xC0 == 0xC0 => {
                let low = *bytes.get(position.checked_add(1)?)?;
                after.get_or_insert(position.checked_add(2)?);
                jumps += 1;
                if jumps > MAX_POINTER_JUMPS {
                    return None;
                }
                position = (usize::from(l & 0x3F) << 8) | usize::from(low);
            }
            l if l & 0xC0 == 0 => {
                let length = usize::from(l);
                let from = position.checked_add(1)?;
                let to = from.checked_add(length)?;
                let label = bytes.get(from..to)?;
                wire_len += length + 1;
                if wire_len > MAX_NAME_BYTES {
                    return None;
                }
                labels.push(String::from_utf8_lossy(label).into_owned());
                position = to;
            }
            _ => return None,
        }
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    let pair: [u8; 2] = bytes.get(at..end)?.try_into().ok()?;
    Some(u16::from_be_bytes(pair))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a name without compression.
    fn wire_name(name: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for label in name.split('.') {
            out.push(u8::try_from(label.len()).unwrap());
            out.extend_from_slice(label.as_bytes());
        }
        out.push(0);
        out
    }

    fn header(answers: u16) -> Vec<u8> {
        let mut out = vec![0x12, 0x34, 0x84, 0x00, 0, 0];
        out.extend_from_slice(&answers.to_be_bytes());
        out.extend_from_slice(&[0; 4]);
        out
    }

    fn record(name: &[u8], kind: u16, data: &[u8]) -> Vec<u8> {
        let mut out = name.to_vec();
        out.extend_from_slice(&kind.to_be_bytes());
        out.extend_from_slice(&[0x80, 0x01, 0, 0, 0, 120]);
        out.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn builds_an_mdns_query_with_the_unicast_bit() {
        let packet = build_query(7, "_services._dns-sd._udp.local", QueryType::Ptr, true).unwrap();
        assert_eq!(&packet[..2], &[0, 7]);
        assert_eq!(&packet[4..6], &[0, 1], "one question");
        let message = parse_message(&packet).unwrap();
        assert_eq!(message.questions.len(), 1);
        assert_eq!(
            message.questions[0].name.text(),
            "_services._dns-sd._udp.local"
        );
        assert_eq!(message.questions[0].kind, 12);
        assert_eq!(&packet[packet.len() - 2..], &[0x80, 0x01]);
    }

    #[test]
    fn leaves_the_unicast_bit_off_when_not_asked() {
        let packet = build_query(1, "host.local", QueryType::A, false).unwrap();
        assert_eq!(&packet[packet.len() - 2..], &[0x00, 0x01]);
    }

    #[test]
    fn refuses_names_that_cannot_be_encoded() {
        assert!(build_query(1, "", QueryType::A, false).is_none());
        assert!(build_query(1, "a..b", QueryType::A, false).is_none());
        let long_label = "x".repeat(64);
        assert!(build_query(1, &long_label, QueryType::A, false).is_none());
        let long_name = vec!["abcdefgh"; 40].join(".");
        assert!(build_query(1, &long_name, QueryType::A, false).is_none());
    }

    #[test]
    fn builds_the_reverse_name_of_an_address() {
        assert_eq!(
            reverse_name(Ipv4Addr::new(192, 168, 1, 30)),
            "30.1.168.192.in-addr.arpa"
        );
    }

    #[test]
    fn reads_a_ptr_record_with_a_compressed_target() {
        // "_googlecast._tcp.local" PTR "Living room._googlecast._tcp.local", where the target
        // reuses the service name through a compression pointer.
        let mut packet = header(1);
        let service_at = packet.len();
        packet.extend_from_slice(&wire_name("_googlecast._tcp.local"));
        let mut target = vec![11];
        target.extend_from_slice(b"Living room");
        target.extend_from_slice(&[0xC0, u8::try_from(service_at).unwrap()]);
        packet.extend_from_slice(&[0, 12, 0x80, 0x01, 0, 0, 0, 120]);
        packet.extend_from_slice(&u16::try_from(target.len()).unwrap().to_be_bytes());
        packet.extend_from_slice(&target);

        let message = parse_message(&packet).unwrap();
        assert!(message.is_response);
        let [record] = message.records.as_slice() else {
            panic!("one record expected");
        };
        assert_eq!(record.name.text(), "_googlecast._tcp.local");
        let RecordData::Ptr(target) = &record.data else {
            panic!("a PTR record expected");
        };
        assert_eq!(target.first_label(), Some("Living room"));
        assert!(target.ends_with("_GOOGLECAST._tcp.local"));
    }

    #[test]
    fn reads_srv_txt_and_a_records() {
        let mut packet = header(3);
        let instance = wire_name("Kitchen._airplay._tcp.local");
        let host = wire_name("kitchen.local");

        let mut srv = vec![0, 0, 0, 0, 0x1B, 0x58]; // priority, weight, port 7000
        srv.extend_from_slice(&host);
        packet.extend_from_slice(&record(&instance, 33, &srv));

        let txt: Vec<u8> = [&b"model=AppleTV6,2"[..], b"FN=Kitchen TV", b"flag"]
            .iter()
            .flat_map(|entry| {
                let mut out = vec![u8::try_from(entry.len()).unwrap()];
                out.extend_from_slice(entry);
                out
            })
            .collect();
        packet.extend_from_slice(&record(&instance, 16, &txt));
        packet.extend_from_slice(&record(&host, 1, &[192, 168, 1, 30]));

        let message = parse_message(&packet).unwrap();
        assert_eq!(message.records.len(), 3);
        assert_eq!(
            message.records[0].data,
            RecordData::Srv {
                target: Name::from_labels(["kitchen", "local"]),
                port: 7000
            }
        );
        assert_eq!(
            message.records[1].data,
            RecordData::Txt(vec![
                ("model".into(), "AppleTV6,2".into()),
                ("fn".into(), "Kitchen TV".into()),
                ("flag".into(), String::new()),
            ])
        );
        assert_eq!(
            message.records[2].data,
            RecordData::A(Ipv4Addr::new(192, 168, 1, 30))
        );
    }

    #[test]
    fn stops_at_a_pointer_loop() {
        let mut packet = header(1);
        let at = packet.len();
        packet.extend_from_slice(&[0xC0, u8::try_from(at).unwrap()]); // points at itself
        packet.extend_from_slice(&[0, 1, 0, 1, 0, 0, 0, 1, 0, 4, 1, 2, 3, 4]);
        let message = parse_message(&packet).unwrap();
        assert!(message.records.is_empty());
    }

    #[test]
    fn keeps_earlier_records_when_a_later_one_is_cut_off() {
        let mut packet = header(2);
        let host = wire_name("a.local");
        packet.extend_from_slice(&record(&host, 1, &[10, 0, 0, 1]));
        packet.extend_from_slice(&record(&host, 1, &[10, 0, 0, 2])[..12]);
        let message = parse_message(&packet).unwrap();
        assert_eq!(message.records.len(), 1);
    }

    #[test]
    fn ignores_records_it_does_not_know() {
        let mut packet = header(1);
        packet.extend_from_slice(&record(&wire_name("a.local"), 28, &[0; 16]));
        let message = parse_message(&packet).unwrap();
        assert_eq!(message.records[0].data, RecordData::Other);
    }

    #[test]
    fn rejects_garbage_and_short_packets() {
        assert!(parse_message(&[]).is_none());
        assert!(parse_message(&[0; 11]).is_none());
        // Claims one question but ends right after the header.
        assert!(parse_message(&[0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]).is_none());
    }

    /// Calls every function that reads a packet of a device. None may panic, and an answer that
    /// is built must be a well-formed answer to the same lookup.
    fn read_every_way(bytes: &[u8]) {
        let _ = parse_message(bytes);
        let _ = first_question(bytes);
        let _ = cname_targets(bytes);
        let mut copy = bytes.to_vec();
        let _ = set_id(&mut copy, 0xBEEF);
        let header = parse_header(bytes);
        for answer in [
            servfail_for(bytes),
            nxdomain_for(bytes),
            blocked_answer(bytes),
        ]
        .into_iter()
        .flatten()
        {
            let reply = parse_header(&answer).expect("an answer has a header");
            let asked = header.expect("an answer is only made for a packet with a header");
            assert!(reply.is_response, "{bytes:?}");
            assert_eq!(reply.id, asked.id, "{bytes:?}");
            assert_eq!(first_question(&answer), first_question(bytes), "{bytes:?}");
        }
    }

    #[test]
    fn does_not_panic_when_any_function_reads_random_or_damaged_packets() {
        let mut seed = 0x0bad_cafe_u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed.to_be_bytes()[0]
        };
        for length in 0..300 {
            let bytes: Vec<u8> = (0..length).map(|_| next()).collect();
            read_every_way(&bytes);
        }
        // Real lookups, with and without the extension record, cut short and changed byte by byte.
        let valid = [
            query(7, "www.example.com"),
            build_query(7, "www.example.com", QueryType::A, true).unwrap(),
            query(7, &"a".repeat(60)),
            reply_with(
                "a.example",
                &[
                    ("a.example", 5, wire_name("b.example")),
                    ("b.example", 1, vec![10, 0, 0, 1]),
                ],
            ),
        ];
        for packet in valid {
            read_every_way(&packet);
            for end in 0..packet.len() {
                read_every_way(&packet[..end]);
            }
            for place in 0..packet.len() {
                for value in [0x00, 0x01, 0x7F, 0x80, 0xC0, 0xFF, next()] {
                    let mut damaged = packet.clone();
                    damaged[place] = value;
                    read_every_way(&damaged);
                }
            }
        }
    }

    #[test]
    fn matches_name_suffixes_without_regard_to_case() {
        let name = Name::from_labels(["x", "_Tcp", "Local"]);
        assert!(name.ends_with("_tcp.local"));
        assert!(name.ends_with("local"));
        assert!(!name.ends_with("_udp.local"));
        assert!(!name.ends_with("a.b.c.d"));
        assert!(!name.is("_tcp.local"));
        assert!(name.is("X._tcp.LOCAL"));
        assert_eq!(name.parent().text(), "_Tcp.Local");
    }

    /// A standard query for `name` with recursion desired.
    fn query(id: u16, name: &str) -> Vec<u8> {
        let mut packet = build_query(id, name, QueryType::A, false).unwrap();
        packet[2] = 0x01; // recursion desired
        packet
    }

    #[test]
    fn reads_the_header_flags() {
        let header = parse_header(&[0x12, 0x34, 0x83, 0x82, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
        assert_eq!(header.id, 0x1234);
        assert!(header.is_response);
        assert_eq!(header.opcode, 0);
        assert!(header.truncated);
        assert!(header.recursion_desired);
        assert_eq!(header.rcode, 2);
        assert_eq!(header.question_count, 1);
        assert!(parse_header(&[0; 11]).is_none());
    }

    #[test]
    fn finds_the_first_question_as_it_is_on_the_wire() {
        let packet = query(9, "www.example.com");
        let question = first_question(&packet).unwrap();
        let mut expected = wire_name("www.example.com");
        expected.extend_from_slice(&[0, 1, 0, 1]);
        assert_eq!(question, expected.as_slice());
    }

    #[test]
    fn refuses_a_first_question_that_is_compressed_or_cut_off() {
        let mut packet = query(9, "example.com");
        packet[HEADER_LEN] = 0xC0;
        assert!(first_question(&packet).is_none());
        let packet = query(9, "example.com");
        assert!(first_question(&packet[..packet.len() - 1]).is_none());
        assert!(first_question(&[0; HEADER_LEN]).is_none(), "no question");
    }

    #[test]
    fn swaps_the_query_id() {
        let mut packet = query(1, "example.com");
        assert!(set_id(&mut packet, 0xBEEF));
        assert_eq!(parse_header(&packet).unwrap().id, 0xBEEF);
        assert!(!set_id(&mut [0], 1));
    }

    #[test]
    fn answers_a_query_with_a_server_failure() {
        let packet = query(0x4242, "example.com");
        let answer = servfail_for(&packet).unwrap();
        let header = parse_header(&answer).unwrap();
        assert_eq!(header.id, 0x4242);
        assert!(header.is_response);
        assert!(header.recursion_desired);
        assert_eq!(header.rcode, 2);
        assert_eq!(first_question(&answer), first_question(&packet));
        let message = parse_message(&answer).unwrap();
        assert!(message.records.is_empty());
    }

    #[test]
    fn answers_a_query_with_no_such_name_and_keeps_the_opt_record() {
        let packet = with_opt(query(0x4242, "use-application-dns.net"));
        let answer = nxdomain_for(&packet).unwrap();
        let header = parse_header(&answer).unwrap();
        assert_eq!((header.id, header.rcode), (0x4242, 3));
        assert!(header.is_response && header.recursion_desired);
        assert_eq!(first_question(&answer), first_question(&packet));
        assert_eq!(answer[6..10], [0; 4], "no answer and no authority records");
        assert!(answer.ends_with(&EXPECTED_OPT));
        assert!(nxdomain_for(&answer).is_none(), "an answer is not answered");
    }

    /// An answer to a query for `asked` with the given records (name, type, data).
    fn reply_with(asked: &str, records: &[(&str, u16, Vec<u8>)]) -> Vec<u8> {
        let mut packet = query(7, asked);
        packet[2] |= 0x80; // response
        packet[6..8].copy_from_slice(&u16::try_from(records.len()).unwrap().to_be_bytes());
        for (name, kind, data) in records {
            packet.extend_from_slice(&wire_name(name));
            packet.extend_from_slice(&kind.to_be_bytes());
            packet.extend_from_slice(&1u16.to_be_bytes());
            packet.extend_from_slice(&60u32.to_be_bytes());
            packet.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
            packet.extend_from_slice(data);
        }
        packet
    }

    #[test]
    fn lists_the_names_a_chain_of_aliases_points_to() {
        let reply = reply_with(
            "www.shop.example",
            &[
                ("www.shop.example", 5, wire_name("edge.cdn.example")),
                ("edge.cdn.example", 5, wire_name("tracker.ads.example")),
                ("tracker.ads.example", 1, vec![10, 0, 0, 1]),
            ],
        );
        assert_eq!(
            cname_targets(&reply),
            vec!["edge.cdn.example", "tracker.ads.example"]
        );
    }

    #[test]
    fn finds_no_aliases_in_an_answer_without_them_or_one_that_is_cut_off() {
        let plain = reply_with("a.example", &[("a.example", 1, vec![10, 0, 0, 1])]);
        assert!(cname_targets(&plain).is_empty());
        let reply = reply_with(
            "a.example",
            &[
                ("a.example", 5, wire_name("b.example")),
                ("b.example", 5, wire_name("c.example")),
            ],
        );
        assert_eq!(cname_targets(&reply[..reply.len() - 3]), vec!["b.example"]);
        assert!(cname_targets(&[0; 5]).is_empty());
        assert!(cname_targets(&[0xFF; 40]).is_empty());
    }

    /// `packet` with the EDNS0 record that most resolvers send (RFC 6891): an OPT record in the
    /// additional section, asking for 4096-byte answers and the DO flag.
    fn with_opt(mut packet: Vec<u8>) -> Vec<u8> {
        packet[10..12].copy_from_slice(&1u16.to_be_bytes());
        packet.push(0); // the root name
        packet.extend_from_slice(&41u16.to_be_bytes());
        packet.extend_from_slice(&4096u16.to_be_bytes());
        packet.extend_from_slice(&[0, 0, 0x80, 0]); // extended rcode 0, version 0, DO
        packet.extend_from_slice(&0u16.to_be_bytes());
        packet
    }

    /// What an answer to a query with an OPT record ends with: an empty OPT record of ours.
    const EXPECTED_OPT: [u8; 11] = [0, 0, 41, 0x04, 0xD0, 0, 0, 0, 0, 0, 0];

    #[test]
    fn answers_a_server_failure_with_an_opt_record_when_the_query_had_one() {
        let packet = with_opt(query(0x4242, "example.com"));
        let answer = servfail_for(&packet).unwrap();

        assert_eq!(u16_at(&answer, 10), Some(1), "one additional record");
        assert!(answer.ends_with(&EXPECTED_OPT));
        assert_eq!(parse_header(&answer).unwrap().rcode, 2);
        assert!(parse_message(&answer).is_some());
    }

    #[test]
    fn answers_a_blocked_lookup_with_an_opt_record_when_the_query_had_one() {
        for kind in [1_u16, TYPE_AAAA, 65] {
            let packet = with_opt(typed_query(7, "ads.example.com", kind));
            let answer = blocked_answer(&packet).unwrap();

            assert_eq!(u16_at(&answer, 10), Some(1), "type {kind}");
            assert!(answer.ends_with(&EXPECTED_OPT), "type {kind}");
            assert!(parse_message(&answer).is_some(), "type {kind}");
        }
    }

    #[test]
    fn adds_no_opt_record_when_the_query_had_none_or_it_is_cut_off() {
        let plain = query(1, "example.com");
        assert_eq!(u16_at(&servfail_for(&plain).unwrap(), 10), Some(0));
        assert_eq!(u16_at(&blocked_answer(&plain).unwrap(), 10), Some(0));

        let with = with_opt(plain);
        let cut = &with[..with.len() - 3];
        assert_eq!(u16_at(&servfail_for(cut).unwrap(), 10), Some(0));
        assert_eq!(u16_at(&blocked_answer(cut).unwrap(), 10), Some(0));
    }

    #[test]
    fn does_not_answer_what_is_not_a_plain_query() {
        let packet = query(1, "example.com");
        let answer = servfail_for(&packet).unwrap();
        assert!(servfail_for(&answer).is_none(), "an answer is not a query");
        assert!(servfail_for(&packet[..HEADER_LEN]).is_none(), "no question");
        assert!(servfail_for(&[1, 2, 3]).is_none());
    }

    /// A query for `name` of record type `kind`, with the "recursion desired" flag.
    fn typed_query(id: u16, name: &str, kind: u16) -> Vec<u8> {
        let mut packet = query(id, name);
        let at = packet.len() - 4;
        packet[at..at + 2].copy_from_slice(&kind.to_be_bytes());
        packet
    }

    #[test]
    fn answers_a_blocked_ipv4_lookup_with_the_unspecified_address() {
        let packet = query(0x4242, "ads.example.com");
        let answer = blocked_answer(&packet).unwrap();
        let header = parse_header(&answer).unwrap();
        assert_eq!(header.id, 0x4242);
        assert!(header.is_response);
        assert!(header.recursion_desired);
        assert_eq!(header.rcode, 0);
        assert_eq!(first_question(&answer), first_question(&packet));
        let message = parse_message(&answer).unwrap();
        assert_eq!(message.records.len(), 1);
        assert_eq!(
            message.records.first().unwrap().data,
            RecordData::A(Ipv4Addr::UNSPECIFIED)
        );
        assert!(message.records.first().unwrap().name.is("ads.example.com"));
    }

    #[test]
    fn answers_a_blocked_ipv6_lookup_with_the_unspecified_address() {
        let packet = typed_query(7, "ads.example.com", TYPE_AAAA);
        let answer = blocked_answer(&packet).unwrap();
        // 12 header bytes, the question, then name pointer, type, class, ttl, length, address.
        let question = first_question(&packet).unwrap();
        assert_eq!(answer.len(), HEADER_LEN + question.len() + 12 + 16);
        let record = &answer[HEADER_LEN + question.len()..];
        assert_eq!(&record[..2], &[0xC0, 0x0C]);
        assert_eq!(&record[2..4], &TYPE_AAAA.to_be_bytes());
        assert_eq!(&record[4..6], &1u16.to_be_bytes());
        assert_eq!(&record[6..10], &60u32.to_be_bytes());
        assert_eq!(&record[10..12], &16u16.to_be_bytes());
        assert!(record[12..].iter().all(|byte| *byte == 0));
        let header = parse_header(&answer).unwrap();
        assert_eq!(header.rcode, 0);
        assert_eq!(u16_at(&answer, 6), Some(1), "one answer");
    }

    #[test]
    fn answers_a_blocked_lookup_of_another_type_with_no_record() {
        for kind in [65_u16, 15, 16, 255, 12] {
            let packet = typed_query(9, "ads.example.com", kind);
            let answer = blocked_answer(&packet).unwrap();
            let header = parse_header(&answer).unwrap();
            assert_eq!(header.rcode, 0, "type {kind}");
            assert_eq!(u16_at(&answer, 6), Some(0), "type {kind}: no answer");
            assert_eq!(
                answer.len(),
                HEADER_LEN + first_question(&packet).unwrap().len()
            );
        }
    }

    #[test]
    fn answers_no_record_when_the_class_is_not_internet() {
        let mut packet = query(1, "ads.example.com");
        let at = packet.len() - 2;
        packet[at..].copy_from_slice(&3u16.to_be_bytes());
        let answer = blocked_answer(&packet).unwrap();
        assert_eq!(u16_at(&answer, 6), Some(0));
    }

    #[test]
    fn does_not_build_a_blocked_answer_for_what_is_not_a_plain_query() {
        let packet = query(1, "example.com");
        let answer = blocked_answer(&packet).unwrap();
        assert!(
            blocked_answer(&answer).is_none(),
            "an answer is not a query"
        );
        assert!(
            blocked_answer(&packet[..HEADER_LEN]).is_none(),
            "no question"
        );
        assert!(
            blocked_answer(&packet[..packet.len() - 1]).is_none(),
            "cut off"
        );
        assert!(blocked_answer(&[1, 2, 3]).is_none());
        let mut other = packet.clone();
        other[2] |= 0x08; // opcode 1
        assert!(blocked_answer(&other).is_none());
    }
}
