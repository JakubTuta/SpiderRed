//! A small XML reader for UPnP descriptions and answers.
//!
//! It finds elements by name (ignoring any `prefix:`) and reads their text. It is not a general
//! XML parser: no attributes, no schema, no entities beyond the five standard ones and numeric
//! references. Input over 64 KB is refused, and a document that does not close its tags simply
//! gives no result.

/// The largest document that is read.
const MAX_INPUT_BYTES: usize = 64 * 1024;

/// The text of the first element called `tag`, with entities decoded and spaces trimmed.
///
/// `None` when there is no such element, when it is empty, or when it holds other elements
/// instead of text.
pub(crate) fn first_text(doc: &str, tag: &str) -> Option<String> {
    let (inner, _) = find_element(doc, tag, 0)?;
    let text = text_of(inner)?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The inside of every element called `tag`, in document order. Elements inside a match of the
/// same name are not listed again.
pub fn blocks<'a>(doc: &'a str, tag: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some((inner, next)) = find_element(doc, tag, from) {
        found.push(inner);
        from = next;
    }
    found
}

/// The element's inside and the position right after its end tag.
fn find_element<'a>(doc: &'a str, tag: &str, mut from: usize) -> Option<(&'a str, usize)> {
    if doc.len() > MAX_INPUT_BYTES {
        return None;
    }
    loop {
        let start = from + doc.get(from..)?.find('<')?;
        if let Some(after) = skip_special(doc, start) {
            from = after;
            continue;
        }
        let close = start + doc.get(start..)?.find('>')?;
        let inside = doc.get(start + 1..close)?;
        from = close + 1;
        if inside.starts_with('/') || local_name(inside) != tag {
            continue;
        }
        if inside.ends_with('/') {
            return Some(("", from));
        }
        return matching_end(doc, tag, from);
    }
}

/// Finds the end tag that closes the element whose start tag ended at `from`.
fn matching_end<'a>(doc: &'a str, tag: &str, from: usize) -> Option<(&'a str, usize)> {
    let mut depth = 1usize;
    let mut position = from;
    loop {
        let start = position + doc.get(position..)?.find('<')?;
        if let Some(after) = skip_special(doc, start) {
            position = after;
            continue;
        }
        let close = start + doc.get(start..)?.find('>')?;
        let inside = doc.get(start + 1..close)?;
        position = close + 1;
        if let Some(ending) = inside.strip_prefix('/') {
            if local_name(ending) == tag {
                depth -= 1;
                if depth == 0 {
                    return Some((doc.get(from..start)?, position));
                }
            }
        } else if local_name(inside) == tag && !inside.ends_with('/') {
            depth += 1;
        }
    }
}

/// The position after a comment, CDATA section, processing instruction or declaration that
/// starts at `start`. `None` when `start` begins an ordinary tag.
fn skip_special(doc: &str, start: usize) -> Option<usize> {
    let rest = doc.get(start..)?;
    let (opening, closing) = if rest.starts_with("<!--") {
        ("<!--", "-->")
    } else if rest.starts_with("<![CDATA[") {
        ("<![CDATA[", "]]>")
    } else if rest.starts_with("<?") {
        ("<?", "?>")
    } else if rest.starts_with("<!") {
        ("<!", ">")
    } else {
        return None;
    };
    let body = rest.get(opening.len()..)?;
    // An unterminated section swallows the rest of the document.
    Some(
        start
            + opening.len()
            + body
                .find(closing)
                .map_or(body.len(), |at| at + closing.len()),
    )
}

/// The element name without a namespace prefix and without attributes.
fn local_name(inside: &str) -> &str {
    let name = inside
        .trim_end_matches('/')
        .split_whitespace()
        .next()
        .unwrap_or("");
    name.rsplit(':').next().unwrap_or(name)
}

/// The text of an element's inside, or `None` when it holds other elements.
fn text_of(inner: &str) -> Option<String> {
    let mut text = String::new();
    let mut position = 0;
    while let Some(found) = inner.get(position..)?.find('<') {
        let start = position + found;
        text.push_str(&decode(inner.get(position..start)?));
        let rest = inner.get(start..)?;
        if let Some(section) = rest.strip_prefix("<![CDATA[") {
            let end = section.find("]]>")?;
            text.push_str(section.get(..end)?);
            position = start + "<![CDATA[".len() + end + "]]>".len();
        } else if rest.starts_with("<!--") {
            position = skip_special(inner, start)?;
        } else {
            return None;
        }
    }
    text.push_str(&decode(inner.get(position..)?));
    Some(text)
}

/// Replaces `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;` and numeric references. Anything else
/// that starts with `&` is kept as it is.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let candidate = &rest[at..];
        let replacement = candidate
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| Some((entity(&candidate[1..end])?, end)));
        if let Some((character, end)) = replacement {
            out.push(character);
            rest = &candidate[end + 1..];
        } else {
            out.push('&');
            rest = &candidate[1..];
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let digits = name.strip_prefix('#')?;
            let code = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESCRIPTION: &str = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <!-- a comment with <device> inside -->
  <device>
    <deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
    <friendlyName>Living Room &amp; Kitchen TV</friendlyName>
    <deviceList>
      <device><friendlyName>Inner</friendlyName></device>
    </deviceList>
    <serviceList>
      <service><serviceType>a</serviceType><controlURL>/a</controlURL></service>
      <service><serviceType>b</serviceType><controlURL>/b</controlURL></service>
    </serviceList>
  </device>
</root>"#;

    #[test]
    fn reads_text_and_decodes_entities() {
        assert_eq!(
            first_text(DESCRIPTION, "friendlyName").as_deref(),
            Some("Living Room & Kitchen TV"),
            "the first one in document order wins"
        );
        assert_eq!(
            first_text("<a>&#65;&#x42;&lt;&bogus;</a>", "a").as_deref(),
            Some("AB<&bogus;")
        );
    }

    #[test]
    fn ignores_namespace_prefixes_and_attributes() {
        let doc = r#"<s:Envelope><s:Body><u:Reply xmlns:u="x"><NewTotal id="1">42</NewTotal></u:Reply></s:Body></s:Envelope>"#;
        assert_eq!(first_text(doc, "NewTotal").as_deref(), Some("42"));
        assert!(
            first_text(doc, "Reply").is_none(),
            "it holds an element, not text"
        );
    }

    #[test]
    fn reads_cdata_and_skips_comments_inside_text() {
        let doc = "<name><![CDATA[Tom & <Jerry>]]></name>";
        assert_eq!(first_text(doc, "name").as_deref(), Some("Tom & <Jerry>"));
        assert_eq!(
            first_text("<n>a<!-- x -->b</n>", "n").as_deref(),
            Some("ab")
        );
    }

    #[test]
    fn lists_blocks_without_the_ones_nested_inside_a_match() {
        let services = blocks(DESCRIPTION, "service");
        assert_eq!(services.len(), 2);
        assert_eq!(first_text(services[1], "controlURL").as_deref(), Some("/b"));

        let nested = blocks("<d><d>in</d></d><d>next</d>", "d");
        assert_eq!(nested, ["<d>in</d>", "next"]);
    }

    #[test]
    fn handles_self_closing_and_empty_elements() {
        assert!(first_text("<a/>", "a").is_none());
        assert!(first_text("<a></a>", "a").is_none());
        assert!(first_text("<a>  </a>", "a").is_none());
        assert_eq!(blocks("<a/><a>x</a>", "a"), ["", "x"]);
    }

    #[test]
    fn gives_nothing_for_broken_or_oversized_documents() {
        assert!(first_text("<a>never closed", "a").is_none());
        assert!(first_text("<a", "a").is_none());
        assert!(first_text("", "a").is_none());
        assert!(first_text("<!-- never closed <a>x</a>", "a").is_none());
        let huge = format!("<a>{}</a>", "x".repeat(MAX_INPUT_BYTES));
        assert!(first_text(&huge, "a").is_none());
    }

    #[test]
    fn does_not_panic_on_odd_input() {
        let samples = [
            "<<<<",
            "</a></a><a>",
            "<a><b></a></b>",
            "<?xml",
            "<![CDATA[",
            "<a>&#xFFFFFFFF;</a>",
            "<a>&;&&&</a>",
            "<ä>ünï</ä>",
            "<a>\u{1F600}</a>",
        ];
        for sample in samples {
            let _ = first_text(sample, "a");
            let _ = blocks(sample, "a");
        }
    }
}
