use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

#[derive(Debug, Clone, Default)]
pub struct PropfindResponse {
    pub href: String,
    pub displayname: Option<String>,
    pub calendar_color: Option<String>,
    pub resource_type_calendar: bool,
    pub supports_vevent: bool,
    pub writable: bool,
    pub current_user_principal: Option<String>,
    pub calendar_home_set: Option<String>,
    pub calendar_user_addresses: Vec<String>,
    pub schedule_outbox: Option<String>,
    pub getctag: Option<String>,
}

pub fn parse_multistatus(xml: &str) -> Vec<PropfindResponse> {
    let mut reader = Reader::from_str(xml);
    let mut content = String::new();
    let mut responses = Vec::new();
    let mut current = PropfindResponse::default();
    let mut in_response = false;
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                content.clear();
                let local = local_name(&e.name().as_ref());
                path.push(local.clone());
                if local == "response" {
                    in_response = true;
                    current = PropfindResponse::default();
                }
                if local == "calendar" && path.iter().any(|p| p == "resourcetype") {
                    current.resource_type_calendar = true;
                }
                if local == "comp" {
                    for attr in e.attributes().flatten() {
                        if local_name(attr.key.as_ref()) == "name"
                            && attr
                                .normalized_value(XmlVersion::Implicit1_0)
                                .map(|v| v.eq_ignore_ascii_case("VEVENT"))
                                .unwrap_or(false)
                        {
                            current.supports_vevent = true;
                        }
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                let local = local_name(&e.name().as_ref());
                if local == "calendar" && path.iter().any(|p| p == "resourcetype") {
                    current.resource_type_calendar = true;
                }
                if local == "comp" {
                    for attr in e.attributes().flatten() {
                        if local_name(attr.key.as_ref()) == "name"
                            && attr
                                .normalized_value(XmlVersion::Implicit1_0)
                                .map(|v| v.eq_ignore_ascii_case("VEVENT"))
                                .unwrap_or(false)
                        {
                            current.supports_vevent = true;
                        }
                    }
                }
                if local == "write" || local == "write-content" || local == "all" {
                    if path.iter().any(|p| p == "current-user-privilege-set") {
                        current.writable = true;
                    }
                }
            }
            Ok(Event::Text(t)) => content.push_str(&t.decode().unwrap_or_default()),
            Ok(Event::CData(t)) => content.push_str(&t.decode().unwrap_or_default()),
            Ok(Event::GeneralRef(reference)) => {
                // Since quick-xml 0.38, references split text into separate events.
                // Resolve only XML built-ins and numeric characters, never a DTD.
                if !append_reference(&mut content, reference) {
                    break;
                }
            }
            Ok(Event::End(e)) => {
                let local = local_name(e.name().as_ref());
                if in_response && !content.trim().is_empty() {
                    let text = content.trim().to_owned();
                    match local.as_str() {
                        "href" => {
                            if path.iter().any(|p| p == "current-user-principal") {
                                current.current_user_principal = Some(text);
                            } else if path.iter().any(|p| p == "calendar-home-set") {
                                current.calendar_home_set = Some(text);
                            } else if path.iter().any(|p| p == "calendar-user-address-set") {
                                current.calendar_user_addresses.push(text);
                            } else if path.iter().any(|p| p == "schedule-outbox-url") {
                                current.schedule_outbox = Some(text);
                            } else if current.href.is_empty() {
                                current.href = text;
                            }
                        }
                        "displayname" => current.displayname = Some(text),
                        "calendar-color" | "color" => current.calendar_color = Some(text),
                        "getctag" | "getetag" => {
                            current.getctag = Some(text.trim_matches('"').to_owned())
                        }
                        _ => {}
                    }
                }
                content.clear();
                if local == "response" && in_response {
                    responses.push(std::mem::take(&mut current));
                    in_response = false;
                }
                path.pop();
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    responses
}

pub fn parse_calendar_query(xml: &str) -> Vec<(String, Option<String>, String)> {
    // href, etag, calendar-data
    let mut reader = Reader::from_str(xml);
    let mut content = String::new();
    let mut out = Vec::new();
    let mut href = String::new();
    let mut etag = None;
    let mut data = String::new();
    let mut in_response = false;
    let mut path: Vec<String> = Vec::new();
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                content.clear();
                let local = local_name(&e.name().as_ref());
                path.push(local.clone());
                if local == "response" {
                    in_response = true;
                    href.clear();
                    etag = None;
                    data.clear();
                }
            }
            Ok(Event::Text(t)) => content.push_str(&t.decode().unwrap_or_default()),
            Ok(Event::CData(t)) => content.push_str(&t.decode().unwrap_or_default()),
            Ok(Event::GeneralRef(reference)) => {
                // Since quick-xml 0.38, references split text into separate events.
                // Resolve only XML built-ins and numeric characters, never a DTD.
                if !append_reference(&mut content, reference) {
                    break;
                }
            }
            Ok(Event::End(e)) => {
                let local = local_name(e.name().as_ref());
                if in_response && !content.trim().is_empty() {
                    let text = content.trim().to_owned();
                    match local.as_str() {
                        "href" if href.is_empty() => href = text,
                        "getetag" => etag = Some(text.trim_matches('"').to_owned()),
                        "calendar-data" => data.push_str(&text),
                        _ => {}
                    }
                }
                content.clear();
                if local == "response" && in_response {
                    if !data.is_empty() {
                        out.push((href.clone(), etag.clone(), data.clone()));
                    }
                    in_response = false;
                }
                path.pop();
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

fn append_reference(out: &mut String, reference: quick_xml::events::BytesRef<'_>) -> bool {
    match reference.resolve_char_ref() {
        Ok(Some(c)) => out.push(c),
        Ok(None) => {
            let Ok(name) = reference.decode() else {
                return false;
            };
            let Some(value) = quick_xml::escape::resolve_xml_entity(&name) else {
                return false;
            };
            out.push_str(value);
        }
        Err(_) => return false,
    }
    true
}

fn local_name(name: &[u8]) -> String {
    let full = String::from_utf8_lossy(name);
    let after_ns = full.rsplit('}').next().unwrap_or(&full);
    after_ns
        .rsplit(':')
        .next()
        .unwrap_or(after_ns)
        .to_ascii_lowercase()
}

pub fn propfind_body(props: &[&str]) -> String {
    let mut body = String::from(
        r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:x="http://apple.com/ns/ical/">
  <d:prop>
"#,
    );
    for prop in props {
        body.push_str("    ");
        body.push_str(prop);
        body.push('\n');
    }
    body.push_str("  </d:prop>\n</d:propfind>");
    body
}

pub fn calendar_query_body(start: &str, end: &str, expand: bool) -> String {
    let expand_xml = if expand {
        format!(
            r#"      <c:expand start="{start}" end="{end}"/>
"#
        )
    } else {
        String::new()
    };
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
    <c:calendar-data>
{expand_xml}    </c:calendar-data>
  </d:prop>
  <c:filter>
    <c:comp-filter name="VCALENDAR">
      <c:comp-filter name="VEVENT">
        <c:time-range start="{start}" end="{end}"/>
      </c:comp-filter>
    </c:comp-filter>
  </c:filter>
</c:calendar-query>"#
    )
}

#[test]
fn calendar_responses_join_split_xml_text_before_trimming() {
    let xml = r#"<response><href>/calendar?a=1&amp;b=2</href>
        <displayname>R &amp; D &#x26; IT</displayname>
        <getetag>&quot;v1&quot;</getetag>
        <calendar-data><![CDATA[SUMMARY:One ]]>&amp; Two</calendar-data></response>"#;
    let found = parse_multistatus(xml);
    assert_eq!(found[0].displayname.as_deref(), Some("R & D & IT"));
    assert_eq!(found[0].href, "/calendar?a=1&b=2");
    assert_eq!(
        parse_calendar_query(xml),
        vec![(
            "/calendar?a=1&b=2".into(),
            Some("v1".into()),
            "SUMMARY:One & Two".into()
        )]
    );
}

#[test]
fn unknown_entities_do_not_produce_partial_calendar_entries() {
    let xml =
        "<response><href>/one&unknown;two</href><calendar-data>test</calendar-data></response>";
    assert!(parse_multistatus(xml).is_empty());
    assert!(parse_calendar_query(xml).is_empty());
}
