//! NetBIOS node status (RFC 1002): asking a Windows PC, NAS or printer for its own name over
//! UDP port 137.

/// The UDP port NetBIOS name service uses.
pub const PORT: u16 = 137;

const HEADER_LEN: usize = 12;
/// `NBSTAT`: the "node status" record type.
const TYPE_NODE_STATUS: u16 = 0x0021;
const CLASS_IN: u16 = 1;
const NAME_ENTRY_LEN: usize = 18;
const GROUP_FLAG: u16 = 0x8000;
/// Name suffix of the workstation service: the name the PC calls itself.
const SUFFIX_WORKSTATION: u8 = 0x00;
/// Name suffix of the file server service.
const SUFFIX_FILE_SERVER: u8 = 0x20;

/// A node status request for the wildcard name `*`, which asks "list all your names".
pub fn node_status_request(id: u16) -> Vec<u8> {
    let mut packet = Vec::with_capacity(HEADER_LEN + 38);
    packet.extend_from_slice(&id.to_be_bytes());
    packet.extend_from_slice(&[0, 0]); // flags: a query
    packet.extend_from_slice(&1u16.to_be_bytes()); // one question
    packet.extend_from_slice(&[0; 6]);

    // The name `*` followed by 15 zero bytes, spread over 32 letters: each half-byte becomes
    // the letter `A` plus its value.
    packet.push(32);
    let mut wildcard = [0u8; 16];
    wildcard[0] = b'*';
    for byte in wildcard {
        packet.push(b'A' + (byte >> 4));
        packet.push(b'A' + (byte & 0x0F));
    }
    packet.push(0);
    packet.extend_from_slice(&TYPE_NODE_STATUS.to_be_bytes());
    packet.extend_from_slice(&CLASS_IN.to_be_bytes());
    packet
}

/// The name a node status answer gives to the device itself: its workstation name, else its
/// file server name. Group names (such as `WORKGROUP`) are ignored.
///
/// `None` when the packet is not a node status answer or has no usable name.
pub fn parse_node_status(bytes: &[u8]) -> Option<String> {
    let flags = u16::from_be_bytes([*bytes.get(2)?, *bytes.get(3)?]);
    let questions = u16::from_be_bytes([*bytes.get(4)?, *bytes.get(5)?]);
    let answers = u16::from_be_bytes([*bytes.get(6)?, *bytes.get(7)?]);
    if flags & 0x8000 == 0 || answers == 0 {
        return None;
    }

    let mut position = HEADER_LEN;
    for _ in 0..questions {
        position = skip_name(bytes, position)?.checked_add(4)?;
    }
    position = skip_name(bytes, position)?;
    // Type, class, time to live, data length.
    let kind = u16::from_be_bytes([*bytes.get(position)?, *bytes.get(position.checked_add(1)?)?]);
    if kind != TYPE_NODE_STATUS {
        return None;
    }
    position = position.checked_add(10)?;
    let count = usize::from(*bytes.get(position)?);
    position = position.checked_add(1)?;

    let mut workstation = None;
    let mut file_server = None;
    for index in 0..count {
        let start = position.checked_add(index.checked_mul(NAME_ENTRY_LEN)?)?;
        let entry = bytes.get(start..start.checked_add(NAME_ENTRY_LEN)?)?;
        let name = readable_name(entry.get(..15)?)?;
        let suffix = *entry.get(15)?;
        let name_flags = u16::from_be_bytes([*entry.get(16)?, *entry.get(17)?]);
        if name_flags & GROUP_FLAG != 0 {
            continue;
        }
        match suffix {
            SUFFIX_WORKSTATION if workstation.is_none() => workstation = Some(name),
            SUFFIX_FILE_SERVER if file_server.is_none() => file_server = Some(name),
            _ => {}
        }
    }
    workstation.or(file_server)
}

/// The 15 name bytes without their padding, if they are plain printable text.
fn readable_name(raw: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(raw).ok()?.trim_end_matches([' ', '\0']);
    let printable = text.chars().all(|c| c.is_ascii_graphic() || c == ' ');
    (!text.is_empty() && printable).then(|| text.to_owned())
}

/// The position after a name that is either a pointer or a run of labels.
fn skip_name(bytes: &[u8], mut position: usize) -> Option<usize> {
    // A name has at most 255 bytes, so 128 labels is more than enough.
    for _ in 0..128 {
        let length = *bytes.get(position)?;
        if length & 0xC0 == 0xC0 {
            return position.checked_add(2);
        }
        if length == 0 {
            return position.checked_add(1);
        }
        position = position.checked_add(usize::from(length))?.checked_add(1)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, suffix: u8, flags: u16) -> Vec<u8> {
        let mut out = format!("{name:<15}").into_bytes();
        out.push(suffix);
        out.extend_from_slice(&flags.to_be_bytes());
        out
    }

    /// An answer that points back at the question name, as real PCs send.
    fn answer(names: &[Vec<u8>]) -> Vec<u8> {
        let mut packet = vec![0x12, 0x34, 0x84, 0x00, 0, 0, 0, 1, 0, 0, 0, 0];
        packet.extend_from_slice(&[0xC0, 0x0C]);
        packet.extend_from_slice(&[0x00, 0x21, 0x00, 0x01, 0, 0, 0, 0]);
        let mut data = vec![u8::try_from(names.len()).unwrap()];
        for name in names {
            data.extend_from_slice(name);
        }
        data.extend_from_slice(&[0; 46]); // statistics
        packet.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
        packet.extend_from_slice(&data);
        packet
    }

    #[test]
    fn builds_the_wildcard_request() {
        let packet = node_status_request(0xABCD);
        assert_eq!(&packet[..2], &[0xAB, 0xCD]);
        assert_eq!(packet[12], 32, "the encoded name has 32 letters");
        assert_eq!(
            std::str::from_utf8(&packet[13..45]).unwrap(),
            "CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        );
        assert_eq!(&packet[45..], &[0, 0x00, 0x21, 0x00, 0x01]);
    }

    #[test]
    fn reads_the_workstation_name() {
        let packet = answer(&[
            entry("DESKTOP-4FG7K", 0x00, 0x0400),
            entry("WORKGROUP", 0x00, 0x8400),
            entry("DESKTOP-4FG7K", 0x20, 0x0400),
        ]);
        assert_eq!(parse_node_status(&packet).as_deref(), Some("DESKTOP-4FG7K"));
    }

    #[test]
    fn skips_group_names() {
        let packet = answer(&[entry("WORKGROUP", 0x00, 0x8400), entry("NAS", 0x20, 0x0400)]);
        assert_eq!(parse_node_status(&packet).as_deref(), Some("NAS"));
    }

    #[test]
    fn gives_nothing_when_every_name_is_a_group_or_unreadable() {
        let packet = answer(&[entry("WORKGROUP", 0x00, 0x8400)]);
        assert_eq!(parse_node_status(&packet), None);
        let mut binary = entry("", 0x00, 0x0400);
        binary[0] = 0x01;
        assert_eq!(parse_node_status(&answer(&[binary])), None);
    }

    #[test]
    fn rejects_questions_and_other_records() {
        let mut packet = answer(&[entry("PC", 0x00, 0x0400)]);
        packet[2] = 0x00; // not a response
        assert_eq!(parse_node_status(&packet), None);

        let mut other = answer(&[entry("PC", 0x00, 0x0400)]);
        other[15] = 0x20; // type NB, not NBSTAT
        assert_eq!(parse_node_status(&other), None);
    }

    #[test]
    fn rejects_truncated_answers() {
        let packet = answer(&[entry("PC", 0x00, 0x0400)]);
        for cut in 0..40 {
            assert_eq!(parse_node_status(&packet[..cut]), None, "cut at {cut}");
        }
        // The name table is cut in the middle of an entry.
        assert_eq!(parse_node_status(&packet[..30]), None);
    }
}
