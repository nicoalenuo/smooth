//! The settings Windows itself offers in its search.
use smooth_core::catalog::{self, Go};
use smooth_core::search::words;
use std::collections::HashSet;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub name: String,
    /// Everything it can be found by, as `search::words` has it.
    pub words: String,
    pub glyph: Option<char>,
    pub go: Go,
}

/// All of them, in the language of Windows. Takes a second or two.
pub fn all() -> Vec<Setting> {
    let dir = std::path::Path::new(&windows_dir()).join(r"ImmersiveControlPanel\Settings");
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("AllSystemSettings"));
    // Windows keeps the list in several forms, the most complete one being the longest.
    let Some(file) = files.max_by_key(|f| f.metadata().map_or(0, |m| m.len())) else { return vec![] };
    let xml = std::fs::read_to_string(file.path()).unwrap_or_default();
    let (mut places, mut names) = (HashSet::new(), HashSet::new());
    let mut out = vec![];
    for e in catalog::parse(&xml) {
        if places.contains(&e.go) {
            continue;
        }
        // What this Windows has no name for, it does not have.
        let Some(name) = text(&e.name).filter(|n| !n.is_empty()) else { continue };
        places.insert(e.go.clone());
        if names.insert(name.clone()) {
            let words = words(&format!("{name} {}", text(&e.words).unwrap_or_default()));
            out.push(Setting { name, words, glyph: e.glyph, go: e.go });
        }
    }
    out
}
fn text(source: &str) -> Option<String> {
    if source.is_empty() {
        return None;
    }
    let mut b = [0u16; 4096];
    unsafe { SHLoadIndirectString(&HSTRING::from(source), &mut b, None).ok()? };
    Some(crate::util::text(&b))
}
fn windows_dir() -> String {
    std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into())
}

pub fn open(go: &Go) -> bool {
    match go {
        Go::Page(args) => unsafe {
            let app = || -> Result<u32> {
                let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
                m.ActivateApplication(w!("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"), &HSTRING::from(args), AO_NONE)
            };
            app().is_ok()
        },
        Go::Run(exe, args) => crate::util::run(&exe.replace("%windir%", &windows_dir()), args, false),
    }
}
