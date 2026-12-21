//! The `strix:` elements an exercise keeps on its content controls (`ContentControl::extra`,
//! kept as they are in the `.docx`, ignored by Word): text elements `<el>…</el>`, JSON in a text
//! element, and empty elements with attributes `<el name="value"/>`. One place reads and writes
//! them, so every reader decodes the same entities.

use serde::Serialize;
use serde::de::DeserializeOwned;
use wordcraft_doc::control::ContentControl;

/// The text as stored in an element: `&`, `<` and `>` escaped (quotes stay as they are).
fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Stored text back as written: the five XML entities decoded (`&amp;` last).
fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The text of element `el` on `ctl` (`None` when absent).
pub(super) fn read(ctl: &ContentControl, el: &str) -> Option<String> {
    let (open, close) = (format!("<{el}>"), format!("</{el}>"));
    ctl.extra.iter().find_map(|x| x.strip_prefix(&open)?.strip_suffix(&close)).map(unescape)
}

/// Removes element `el` from `ctl`, as text (`<el>…</el>`) or with attributes (`<el …/>`).
pub(super) fn remove(ctl: &mut ContentControl, el: &str) {
    let (text, attrs) = (format!("<{el}>"), format!("<{el} "));
    ctl.extra.retain(|x| !x.starts_with(&text) && !x.starts_with(&attrs));
}

/// Sets element `el` on `ctl` to `text`, replacing the one there.
pub(super) fn write(ctl: &mut ContentControl, el: &str, text: &str) {
    remove(ctl, el);
    ctl.extra.push(format!("<{el}>{}</{el}>", escape(text)));
}

/// The value kept as JSON in element `el` (`None` when absent or unreadable).
pub(super) fn read_json<T: DeserializeOwned>(ctl: &ContentControl, el: &str) -> Option<T> {
    serde_json::from_str(&read(ctl, el)?).ok()
}

/// Keeps `value` as JSON in element `el`, replacing the one there (removed when `value` cannot be
/// written).
pub(super) fn write_json<T: Serialize>(ctl: &mut ContentControl, el: &str, value: &T) -> Result<(), serde_json::Error> {
    remove(ctl, el);
    let json = serde_json::to_string(value)?;
    write(ctl, el, &json);
    Ok(())
}

/// Attribute `name` of element `<el …/>` on `ctl` (`None` when either is absent).
pub(super) fn attr(ctl: &ContentControl, el: &str, name: &str) -> Option<String> {
    let open = format!("<{el} ");
    let found = ctl.extra.iter().find_map(|x| x.strip_prefix(&open))?;
    let key = format!("{name}=\"");
    let at = found.match_indices(&key).find(|(i, _)| *i == 0 || found.get(..*i).is_some_and(|b| b.ends_with(char::is_whitespace)))?.0;
    let rest = found.get(at + key.len()..)?;
    let (value, _) = rest.split_once('"')?;
    Some(unescape(value))
}

/// Sets element `<el …/>` on `ctl` to the attributes `attrs`, replacing the one there.
pub(super) fn write_attrs(ctl: &mut ContentControl, el: &str, attrs: &[(&str, String)]) {
    remove(ctl, el);
    let attrs: String = attrs.iter().map(|(name, value)| format!(" {name}=\"{}\"", escape(value).replace('"', "&quot;"))).collect();
    ctl.extra.push(format!("<{el}{attrs}/>"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn text_round_trips_every_entity() {
        let mut ctl = ContentControl::default();
        let text = r#"a & b < c > d "e" 'f' &amp;"#;
        write(&mut ctl, "strix:t", text);
        assert_eq!(ctl.extra, vec![r#"<strix:t>a &amp; b &lt; c &gt; d "e" 'f' &amp;amp;</strix:t>"#.to_string()]);
        assert_eq!(read(&ctl, "strix:t").as_deref(), Some(text));
        // A writer that escaped the quotes too reads back the same.
        ctl.extra = vec!["<strix:t>&quot;x&apos; &lt;</strix:t>".into()];
        assert_eq!(read(&ctl, "strix:t").as_deref(), Some("\"x' <"));
    }

    #[test]
    fn json_round_trips_quotes() {
        let mut ctl = ContentControl::default();
        let mut value = BTreeMap::new();
        value.insert("say".to_string(), r#"l'"area" & <b>"#.to_string());
        write_json(&mut ctl, "strix:j", &value).unwrap();
        write_json(&mut ctl, "strix:j", &value).unwrap();
        assert_eq!(ctl.extra.len(), 1);
        assert_eq!(read_json::<BTreeMap<String, String>>(&ctl, "strix:j"), Some(value));
        assert_eq!(read_json::<BTreeMap<String, String>>(&ctl, "strix:none"), None);
    }

    #[test]
    fn attributes_round_trip_and_remove() {
        let mut ctl = ContentControl::default();
        write(&mut ctl, "strix:other", "x");
        write_attrs(&mut ctl, "strix:a", &[("num", "3".into()), ("level", "1".into())]);
        assert_eq!(ctl.extra.last().map(String::as_str), Some(r#"<strix:a num="3" level="1"/>"#));
        assert_eq!(attr(&ctl, "strix:a", "level").as_deref(), Some("1"));
        assert_eq!(attr(&ctl, "strix:a", "um"), None);
        assert_eq!(attr(&ctl, "strix:a", "missing"), None);
        write_attrs(&mut ctl, "strix:a", &[("q", r#"a"b&"#.into())]);
        assert_eq!(attr(&ctl, "strix:a", "q").as_deref(), Some(r#"a"b&"#));
        remove(&mut ctl, "strix:a");
        assert_eq!(ctl.extra, vec!["<strix:other>x</strix:other>".to_string()]);
    }
}
