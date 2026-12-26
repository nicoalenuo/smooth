//! The settings Windows can open, read from the list it keeps for its own search.

/// Where a setting is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Go {
    /// What the Settings app is told when it starts.
    Page(String),
    /// A program and its arguments.
    Run(String, String),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Where its name and the words to find it by are kept; Windows turns these into its own language.
    pub name: String,
    pub words: String,
    pub glyph: Option<char>,
    pub go: Go,
}

/// Many settings are listed more than once under other names. The plain one comes before its variants.
pub fn parse(xml: &str) -> Vec<Entry> {
    let mut v: Vec<(bool, Entry)> = xml.split("<SearchableContent").skip(1).filter_map(entry).collect();
    v.sort_by_key(|e| e.0);
    v.into_iter().map(|e| e.1).collect()
}

fn between<'a>(s: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let s = &s[s.find(from)? + from.len()..];
    Some(s[..s.find(to)?].trim()).filter(|t| !t.is_empty())
}
fn entry(s: &str) -> Option<(bool, Entry)> {
    let file = between(s, "<Filename>", "<")?;
    let variant = file.rsplit_once('-').is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    // Some pictures are in a font of the Settings app itself.
    let ours = between(s, "<FontFamily>", "<").is_some_and(|f| f.starts_with("Segoe"));
    let glyph = between(s, "<Glyph>", "<").filter(|_| ours).and_then(|g| g.chars().next()).filter(|c| ('\u{E000}'..='\u{F8FF}').contains(c));
    let go = match between(s, "<DeepLink>", "<") {
        // Whether such a condition is met only Windows knows.
        Some(_) if s.contains("<Condition>") => return None,
        Some(link) => program(&link.replace("&quot;", "\"").replace("&amp;", "&"))?,
        None => page(s)?,
    };
    let name = between(s, "<Description>", "<")?.to_string();
    let words = between(s, "<HighKeywords>", "<").unwrap_or_default().to_string();
    Some((variant, Entry { name, words, glyph, go }))
}
fn page(s: &str) -> Option<Go> {
    let path = between(s, "<Path>", "</Path>").or_else(|| between(s, "<SettingPaths>", "</SettingPaths>"))?;
    let page = between(path, "<Node Type=\"Page\">", "<").or_else(|| between(path, "<PageID>", "<"))?;
    // The last step on the way is the setting itself.
    let last = path.rfind("<Node ").and_then(|i| between(&path[i..], ">", "<"));
    let target = last.or_else(|| between(path, "<SettingID>", "<")).or_else(|| between(path, "<GroupID>", "<")).filter(|t| *t != page);
    Some(Go::Page(match target {
        Some(t) => format!("page={page}&target={t}&ActivationType=Search"),
        None => format!("page={page}"),
    }))
}
fn program(link: &str) -> Option<Go> {
    if link.starts_with("Microsoft.") {
        // A page of the old Control Panel.
        let args = match link.split_once('\\') {
            Some((name, page)) => format!("/name {name} /page {page}"),
            None => format!("/name {link}"),
        };
        return Some(Go::Run(r"%windir%\system32\control.exe".into(), args));
    }
    let end = link.find(".exe").filter(|_| link.starts_with("%windir%"))? + 4;
    Some(Go::Run(link[..end].into(), link[end..].trim().into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_what_windows_lists() {
        let item = |file: &str, app: &str, way: &str| {
            format!("<SearchableContent><Filename>{file}</Filename><ApplicationInformation>{app}</ApplicationInformation><SettingIdentity>{way}</SettingIdentity><SettingInformation><Description>@{{{file}}}</Description><HighKeywords>@k</HighKeywords></SettingInformation></SearchableContent>")
        };
        let nodes =
            "<SettingPaths><Path><Node Type=\"Page\">Devices</Node><Node Type=\"Group\">G</Node><Node Type=\"Setting\">Radio</Node></Path><Path><Node Type=\"Page\">Other</Node></Path></SettingPaths>";
        let ids = "<SettingPaths><Path><PageID>Devices</PageID><GroupID>G</GroupID><SettingID>Radio</SettingID></Path></SettingPaths>";
        let glyph = "<FontFamily>Segoe Fluent Icons</FontFamily><Glyph>\u{E702}</Glyph>";
        let xml = [
            item("Radio-2", glyph, nodes),
            item("Radio", glyph, nodes),
            item("Ids", "<FontFamily>Settings Fluent Icons</FontFamily><Glyph>\u{E702}</Glyph>", ids),
            item("Page", "", "<SettingPaths><Path><Node Type=\"Page\">Devices</Node></Path></SettingPaths>"),
            item("Old", "<DeepLink>Microsoft.System\\pageName</DeepLink>", ""),
            item("Tool", "<DeepLink>%windir%\\system32\\perfmon.exe /report</DeepLink>", ""),
            item("Unsure", "<DeepLink>%windir%\\system32\\a.exe</DeepLink>", "<Condition>x</Condition>"),
            item("Defender", "<DeepLink>AppBrowser</DeepLink>", ""),
        ]
        .concat();
        let v = parse(&xml);
        let radio = Go::Page("page=Devices&target=Radio&ActivationType=Search".into());
        let run = |a: &str, b: &str| Go::Run(a.into(), b.into());
        assert_eq!(
            v.iter().map(|e| (e.name.as_str(), &e.go)).collect::<Vec<_>>(),
            [
                ("@{Radio}", &radio),
                ("@{Ids}", &radio),
                ("@{Page}", &Go::Page("page=Devices".into())),
                ("@{Old}", &run(r"%windir%\system32\control.exe", "/name Microsoft.System /page pageName")),
                ("@{Tool}", &run(r"%windir%\system32\perfmon.exe", "/report")),
                ("@{Radio-2}", &radio),
            ]
        );
        assert_eq!((v[0].glyph, v[1].glyph, v[0].words.as_str()), (Some('\u{E702}'), None, "@k"));
        assert!(parse("<SearchableContent><Filename>").is_empty());
    }
}
