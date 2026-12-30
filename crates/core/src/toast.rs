//! What a notification says and shows, taken from its original text (XML).

/// The words in it, one entry for each piece of text that is not empty.
pub fn lines(xml: &str) -> Vec<String> {
    let mut out = vec![];
    // Buttons and fields come after the visible part.
    let mut rest = &xml[..xml.find("</visual").unwrap_or(xml.len())];
    while let Some(i) = rest.find("<text") {
        rest = &rest[i + 5..];
        let Some(end) = end_of_tag(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') || !tag.is_empty() && !tag.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(n) = after.find("</text") else { break };
        let words = match after[..n].trim().strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")) {
            Some(t) => t.trim().to_string(),
            None => plain(&after[..n]).trim().to_string(),
        };
        rest = &after[n..];
        if !words.is_empty() {
            // However a file ends its lines, XML has only one way.
            out.push(words.replace("\r\n", "\n"));
        }
    }
    out
}
/// A `>` inside of quotes does not end a tag.
fn end_of_tag(s: &str) -> Option<usize> {
    let mut quote = None;
    s.char_indices().find_map(|(i, c)| {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
        None
    })
}

/// A picture shown beside the words, usually whoever wrote them.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub path: String,
    pub round: bool,
}

/// The picture that stands in for the app's icon, if it is a file on this PC.
pub fn face(xml: &str) -> Option<Face> {
    let mut rest = xml;
    while let Some(i) = rest.find("<image") {
        rest = &rest[i + 6..];
        let tag = &rest[..rest.find('>')?];
        if attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("appLogoOverride")) {
            let path = file(&attr(tag, "src")?)?;
            return Some(Face { path, round: attr(tag, "hint-crop").is_some_and(|c| c.eq_ignore_ascii_case("circle")) });
        }
    }
    None
}

/// What can be done with a notification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    /// A field to write in, by what it says while it is empty.
    pub field: Option<String>,
    /// The button next to the field.
    pub send: Option<String>,
    pub buttons: Vec<String>,
}
/// Its field and buttons. What Windows has to give a name is left out.
pub fn offer(xml: &str) -> Offer {
    let mut out = Offer::default();
    let mut id = None;
    for (name, tag) in actions(xml) {
        if name == "input" {
            if id.is_none() && attr(tag, "type").is_some_and(|t| t.trim().eq_ignore_ascii_case("text")) {
                (id, out.field) = (attr(tag, "id"), Some(attr(tag, "placeHolderContent").unwrap_or_default().trim().into()));
            }
            continue;
        }
        let Some(label) = label(tag) else { continue };

        if id.is_some() && attr(tag, "hint-inputId") == id {
            out.send = Some(label);
        } else {
            out.buttons.push(label);
        }
    }
    out
}
/// What a button says, unless it is no real one or Windows has to give it a name.
fn label(tag: &str) -> Option<String> {
    let menu = attr(tag, "placement").is_some_and(|p| p.trim().eq_ignore_ascii_case("contextMenu"));
    attr(tag, "content").map(|c| c.trim().to_string()).filter(|c| !menu && !c.is_empty() && !c.starts_with("ms-resource:"))
}
/// The fields come before the buttons.
fn actions(xml: &str) -> Vec<(&str, &str)> {
    let mut out = vec![];
    let mut rest = xml.find("<actions").map_or("", |i| &xml[i + 8..]);
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        if rest.starts_with("/actions") {
            break;
        }
        let Some(end) = end_of_tag(rest) else { break };
        let (name, tag) = rest[..end].split_at(rest[..end].find(char::is_whitespace).unwrap_or(end));
        if matches!(name, "input" | "action") {
            out.push((name, tag));
        }
        rest = &rest[end..];
    }
    out
}

/// How long Windows shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lasts {
    /// As long as the user has set.
    #[default]
    Usual,
    Long,
    /// Until somebody answers it, or whoever sent it takes it back: calls, alarms, reminders.
    Stays,
}
pub fn lasts(xml: &str) -> Lasts {
    let says = |n: &str| head(xml).and_then(|tag| attr(tag, n)).unwrap_or_default().to_ascii_lowercase();
    match says("scenario").as_str() {
        "incomingcall" => Lasts::Stays,
        // Without a button there would be nothing to answer with.
        "alarm" | "reminder" if actions(xml).iter().any(|a| a.0 == "action") => Lasts::Stays,
        _ if says("duration") == "long" => Lasts::Long,
        _ => Lasts::Usual,
    }
}
/// What it comes down to when somebody does something with a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// An address anybody can open.
    Link(String),
    /// Words only the program that sent it understands, with what was written and chosen, each under its name.
    Tell(String, Vec<(String, String)>),
}
/// `button`: one of its buttons, or else the notification itself. `text`: what was written in its field.
pub fn answer(xml: &str, button: Option<&str>, text: &str) -> Option<Answer> {
    let (tag, to) = match button {
        None => (head(xml)?, "launch"),
        Some(b) => (actions(xml).into_iter().find(|a| a.0 == "action" && label(a.1).as_deref() == Some(b))?.1, "arguments"),
    };
    let to = attr(tag, to).unwrap_or_default();
    match attr(tag, "activationType").unwrap_or_default().to_ascii_lowercase().as_str() {
        "protocol" => is_link(&to).then_some(Answer::Link(to)),
        // To be reminded later: only Windows can do that.
        "system" => None,
        _ => Some(Answer::Tell(to, if button.is_some() { inputs(xml, text) } else { vec![] })),
    }
}
/// How a program made with Electron, such as Discord, is told which of its notifications was clicked. It rarely writes
/// anything about that into them, but remembers where each leads by its name. It takes the words apart at these signs, so a
/// name with one of them would not arrive whole.
pub fn click_on(name: &str) -> Option<String> {
    (!name.is_empty() && !name.contains(['&', '='])).then(|| format!("type=click&tag={name}"))
}
/// Every field and list to choose from has a value. Only the first field is ever shown, see `offer`.
fn inputs(xml: &str, text: &str) -> Vec<(String, String)> {
    let mut text = Some(text);
    let mut value = |tag: &str| {
        let written = attr(tag, "type").filter(|t| t.trim().eq_ignore_ascii_case("text")).and_then(|_| text.take());
        written.map(String::from).or_else(|| attr(tag, "defaultInput")).unwrap_or_default()
    };
    actions(xml).into_iter().filter(|a| a.0 == "input").filter_map(|a| Some((attr(a.1, "id")?, value(a.1)))).collect()
}
/// What can still be done once it is only in the list. `known`: the program that sent it can be told.
pub fn later(xml: &str, known: bool) -> Offer {
    let able = |b: &String| match answer(xml, Some(b), "") {
        Some(Answer::Link(_)) => true,
        Some(Answer::Tell(..)) => known,
        None => false,
    };
    let mut o = offer(xml);
    o.buttons.retain(able);
    o.send = o.send.filter(able);
    // What was written has to get somewhere.
    if !known || o.send.is_none() && o.buttons.is_empty() {
        (o.field, o.send) = (None, None);
    }
    o
}
/// What the notification as a whole says about itself.
fn head(xml: &str) -> Option<&str> {
    let rest = &xml[xml.find("<toast")? + 6..];
    Some(&rest[..end_of_tag(rest)?]).filter(|t| t.is_empty() || t.starts_with(char::is_whitespace))
}
/// `ms-settings:…` or `https://…`, but no file and nothing that starts a program by its path. Nor has a notification a reason
/// to look through the folders of another computer, or to start a troubleshooter that runs what it is told.
fn is_link(s: &str) -> bool {
    let Some((scheme, _)) = s.split_once(':') else { return false };
    // One letter is a drive.
    let named = scheme.len() > 1 && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    named && !["file", "shell", "search", "search-ms", "ms-msdt"].iter().any(|n| scheme.eq_ignore_ascii_case(n))
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let mut at = 0;
    loop {
        let i = at + tag[at..].find(name)?;
        at = i + name.len();
        let Some(v) = tag[at..].trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        if !tag[..i].ends_with(char::is_whitespace) {
            continue;
        }
        let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let v = &v[1..];
        return Some(plain(&v[..v.find(q)?]));
    }
}
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').unwrap_or(0);
        let c = match rest.get(1..end).unwrap_or("") {
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            n => n.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())).and_then(char::from_u32),
        };
        // Whatever it is instead stays as it is.
        out.push(c.unwrap_or('&'));
        rest = &rest[if c.is_some() { end + 1 } else { 1 }..];
    }
    out + rest
}
/// `C:\…` or `file:///C:/…`. Whatever would have to be fetched is left alone.
fn file(src: &str) -> Option<String> {
    let p = match src.get(..5) {
        Some(f) if f.eq_ignore_ascii_case("file:") => decode(src[5..].trim_start_matches('/')),
        _ => src.to_string(),
    };
    let p = p.replace('/', "\\");
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then_some(p)
}
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) => {
                out.push(c);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_words() {
        let xml = &r#"<toast launch="a>b"><visual><binding template="ToastGeneric"><text hint-maxLines="1"> Ola &amp; Jan </text><text/><text></text>
            <image src="x"/><group><subgroup><text id='2' lang="a>b">1 &lt; 2 &#380;&#x142;&nbsp;</text></subgroup></group><text><![CDATA[a & b]]></text><text>c{end}d</text></binding></visual>
            <actions><input id="r" type="text"/><action content="x"/><text>no</text></actions></toast>"#
            .replace("{end}", "\r\n");
        assert_eq!(lines(xml), ["Ola & Jan", "1 < 2 żł&nbsp;", "a & b", "c\nd"]);
        for x in ["", "<text", "<text>", "<text>ą", "<texts>a</texts>", "<text a=\"", "<toast><visual/></toast>", "&", "<text>&</text"] {
            assert!(lines(x).iter().all(|l| l == "&"), "{x}");
        }
    }
    #[test]
    fn finds_who_wrote() {
        let f = |p: &str, round| Some(Face { path: p.into(), round });
        assert_eq!(face(r#"<toast><image placement="hero" src="C:\a.png"/><image placement="appLogoOverride" hint-crop="circle" src="C:\b &amp; c.png"/></toast>"#), f(r"C:\b & c.png", true));
        assert_eq!(face("<image src='file:///C%3A%5CTemp%5Cz%C4%85b.png' placement = 'appLogoOverride'/>"), f(r"C:\Temp\ząb.png", false));
        assert_eq!(face(r#"<image id="1" placement="appLogoOverride" src="C:\Temp/x"/>"#), f(r"C:\Temp\x", false));
    }
    #[test]
    fn finds_where_a_click_leads() {
        let link = |x: &str| answer(x, None, "").and_then(|a| if let Answer::Link(l) = a { Some(l) } else { None });
        let to = |l: &str| Some(l.to_string());
        assert_eq!(link(r#"<toast activationType="protocol" launch="ms-settings:printers"><visual/></toast>"#), to("ms-settings:printers"));
        assert_eq!(link("<?xml version='1.0'?><toast launch='https://example.com/?a=1&amp;b=>' scenario='reminder' activationType = 'Protocol'/>"), to("https://example.com/?a=1&b=>"));
        for x in [
            "",
            "<toast",
            "<toast>",
            "<toasts activationType=\"protocol\" launch=\"a-b:c\"/>",
            // Only the program itself knows what this means.
            r#"<toast launch="ms-settings:printers"/>"#,
            r#"<toast activationType="foreground" launch="ms-settings:printers"/>"#,
            r#"<toast activationType="protocol"/>"#,
            // A button leads somewhere else than the notification.
            r#"<toast><actions><action activationType="protocol" launch="ms-settings:printers"/></actions></toast>"#,
            // Nothing that would start a program or open a file.
            r#"<toast activationType="protocol" launch=""/>"#,
            r#"<toast activationType="protocol" launch="calc.exe"/>"#,
            r#"<toast activationType="protocol" launch="C:\Windows\notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="\\server\a.exe"/>"#,
            r#"<toast activationType="protocol" launch="File:///C:/Windows/notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="shell:AppsFolder\x"/>"#,
            r#"<toast activationType="protocol" launch="search-ms:query=a&amp;crumb=location:\\server\b"/>"#,
            r#"<toast activationType="protocol" launch="Search:query=a"/>"#,
            r#"<toast activationType="protocol" launch="MS-MSDT:/id a"/>"#,
            r#"<toast activationType="protocol" launch=" ms-settings:printers"/>"#,
            r#"<toast activationType="protocol" launch="1a:b"/>"#,
        ] {
            assert_eq!(link(x), None, "{x}");
        }
    }
    #[test]
    fn finds_what_can_be_done() {
        let s = |t: &str| Some(t.to_string());
        let chat = r#"<toast><visual><binding><text>x</text></binding></visual><actions><input id="when" type="selection" title="no"><selection id="5" content="no"/></input>
            <input id="r" type="text" placeHolderContent="Reply &amp; send"/><action content="Send" hint-inputId='r' arguments="a>b"/><action
            content=" Like " arguments="x"/><action content="Mute" placement="contextMenu" arguments="x"/><action activationType="system" arguments="snooze" hint-inputId="when" content=""/>
            <action content="Later" hint-inputId="when" arguments="x"/></actions></toast>"#;
        assert_eq!(offer(chat), Offer { field: s("Reply & send"), send: s("Send"), buttons: vec!["Like".into(), "Later".into()] });
        assert_eq!(offer(r#"<toast><actions><action content="Answer"/></actions></toast><action content="no"/>"#).buttons, ["Answer"]);
        for x in ["", "<actions", "<actions><", "<actions><action", "<actions><action content=\"", "<actions/>", "<toast><action content=\"no\"/></toast>"] {
            assert_eq!(offer(x), Offer::default(), "{x}");
        }
    }
    #[test]
    fn knows_what_to_say_to_whom() {
        let tell = |to: &str, with: &[(&str, &str)]| Some(Answer::Tell(to.into(), with.iter().map(|w| (w.0.to_string(), w.1.to_string())).collect()));
        let chat = r#"<toast launch="open&amp;7"><actions><input id="r" type="text"/><input id="when" type="selection" defaultInput="15"/><input id="s" type="text"/>
            <action content="Send" hint-inputId="r" arguments="send=7"/><action content="Like" arguments="like>7" activationType="background"/>
            <action content="Site" activationType="protocol" arguments="https://example.com/"/><action content="Bad" activationType="protocol" arguments="C:\a.exe"/>
            <action content="Snooze" activationType="system" arguments="snooze"/><action content="Mute" placement="contextMenu" arguments="mute"/></actions></toast>"#;
        assert_eq!(answer(chat, None, "Yes"), tell("open&7", &[]));
        let device = r#"<toast><visual><binding template="ToastText02"><text id="1">Phone</text></binding></visual></toast>"#;
        assert_eq!(answer(device, None, ""), tell("", &[]), "what Windows asks about a new device says nothing about itself");
        assert_eq!(answer(chat, Some("Send"), "Yes"), tell("send=7", &[("r", "Yes"), ("when", "15"), ("s", "")]));
        assert_eq!(answer(chat, Some("Like"), ""), tell("like>7", &[("r", ""), ("when", "15"), ("s", "")]));
        assert_eq!(answer(chat, Some("Site"), ""), Some(Answer::Link("https://example.com/".into())));
        for b in ["Bad", "Snooze", "Mute", "None"] {
            assert_eq!(answer(chat, Some(b), ""), None, "{b}");
        }
        assert_eq!(later(chat, true), Offer { field: Some(String::new()), send: Some("Send".into()), buttons: vec!["Like".into(), "Site".into()] });
        // Without the program there is nobody to read an answer.
        assert_eq!(later(chat, false), Offer { buttons: vec!["Site".into()], ..Default::default() });
        assert_eq!(later(r#"<toast><actions><input id="r" type="text"/></actions></toast>"#, true), Offer::default());
    }
    #[test]
    fn a_click_is_told_by_name() {
        assert_eq!(click_on("n#https://a.b#07").as_deref(), Some("type=click&tag=n#https://a.b#07"));
        assert_eq!(["", "a&type=reply", "a=b"].map(click_on), [None, None, None]);
    }
    #[test]
    fn knows_how_long_it_stays() {
        let button = r#"<actions><action content="x"/></actions></toast>"#;
        for (x, is) in [
            (r#"<toast scenario="incomingCall">"#.to_string(), Lasts::Stays),
            (format!("<?xml version='1.0'?><toast launch='a>b' scenario = 'Alarm'>{button}"), Lasts::Stays),
            (format!(r#"<toast scenario="reminder">{button}"#), Lasts::Stays),
            (r#"<toast scenario="reminder">"#.into(), Lasts::Usual),
            (r#"<toast duration="long" scenario="urgent"/>"#.into(), Lasts::Long),
            (r#"<toast><visual scenario="incomingCall"/></toast>"#.into(), Lasts::Usual),
            ("<toast scenario=".into(), Lasts::Usual),
            (String::new(), Lasts::Usual),
        ] {
            assert_eq!(lasts(&x), is, "{x}");
        }
    }
    #[test]
    fn leaves_the_rest_alone() {
        for x in [
            "",
            "<image",
            "<image >",
            r#"<image src="C:\a.png"/>"#,
            r#"<image placement="appLogoOverride" src="https://example.com/a.png"/>"#,
            r#"<image placement="appLogoOverride" src="ms-appx:///a.png"/>"#,
            r#"<image placement="appLogoOverride" src="\\server\a.png"/>"#,
            r#"<image placement="appLogoOverride" xsrc="C:\a.png"/>"#,
            "<image placement=\"appLogoOverride\" src=\"ą",
        ] {
            assert_eq!(face(x), None, "{x}");
        }
    }
}
