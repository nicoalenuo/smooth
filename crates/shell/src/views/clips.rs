//! What waits in the pill: how each thing looks in the list, and the card of a screenshot that was
//! just taken.
use crate::icons::BIG;
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::{plural, tr};
use smooth_core::stash::{StashItem, StashKind};
use smooth_core::Rect;

fn base(path: &str) -> &str {
    path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(path)
}
/// How many things there are.
pub fn several(n: usize) -> String {
    plural(n as u64, "item", "items", ["element", "elementy", "elementów"], ["elemento", "elementos"])
}
/// The names of files that came together.
pub fn names(i: &StashItem) -> String {
    match &i.kind {
        // More than that is never seen.
        StashKind::Files(f) if f.len() > 1 => f.iter().take(20).map(|f| base(f)).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}
/// What a thing is called.
pub fn title(i: &StashItem) -> String {
    match &i.kind {
        StashKind::Text(_) => match i.link() {
            Some(l) => l.split_once("://").map_or(l, |x| x.1).trim_start_matches("www.").trim_end_matches('/').to_string(),
            None => i.line(),
        },
        StashKind::Files(f) if f.len() > 1 => several(f.len()),
        StashKind::Files(f) => f.first().map(|f| base(f)).unwrap_or_default().to_string(),
        StashKind::Image(_) if i.shot() => tr("Screenshot").into(),
        StashKind::Image(_) => tr("Picture").into(),
    }
}
/// The small picture of it: itself, its icon, its colour, or a sign.
pub fn tile(ui: &Ui, i: &StashItem, r: Rect) {
    let radius = r.h * space::ICON;
    let c = ui.c;
    if !ui.p.sees(r) {
        return;
    }
    let sign = match &i.kind {
        _ if i.face().is_some() => match i.face().and_then(|p| ui.st.icon(&format!("preview:{p}"))) {
            Some(b) => {
                ui.p.image(&b, r, radius, 1.0);
                return ui.p.stroke(r, radius, 1.0, c.line);
            }
            None => g::PICTURE,
        },
        StashKind::Text(_) if i.link().is_some() => g::LINK,
        StashKind::Text(_) => match i.color() {
            Some(col) => {
                ui.p.fill(r, radius, col);
                return ui.p.stroke(r, radius, 1.0, c.line);
            }
            None => g::TEXT,
        },
        StashKind::Files(f) => {
            let s = (r.h * 0.74).min(34.0);
            return ui.picture(&IconRef::File(f.first().cloned().unwrap_or_default()), r.center(s, s));
        }
        StashKind::Image(_) => g::PICTURE,
    };
    ui.p.fill(r, radius, c.track);
    ui.glyph(sign, r, (r.h * 0.5).min(space::MAJOR), c.dim);
}

const SHOT_W: f32 = 396.0;
const SHOT_FOOT: f32 = 40.0;
/// What is empty below the text there, and next to the sign of the last button.
const SHOT_SLACK: f32 = 6.0;
const SHOT_OUT: f32 = space::slack(36.0, 15.0);

fn shot_item(st: &State) -> Option<&StashItem> {
    st.stash.get(st.shot?.id)
}
pub fn shot_size(st: &State) -> (f32, f32) {
    let shape = shot_item(st).and_then(|i| i.picture).map_or(0.6, |p| p.h as f32 / p.w.max(1) as f32);
    (SHOT_W, 2.0 * space::PAD + ((SHOT_W - 2.0 * space::PAD) * shape).clamp(96.0, 250.0).round() + 8.0 + SHOT_FOOT - SHOT_SLACK)
}
/// The screenshot preview, ready to drag away, draw on, keep or delete.
pub fn shot(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(i) = shot_item(st) else { return };
    let Some(p) = i.face() else { return };
    let mut a = ui.p.area().inset(space::PAD, space::PAD);
    a.h += SHOT_SLACK;
    let mut foot = a.cut_bottom(SHOT_FOOT);
    foot.w += SHOT_OUT;
    a.cut_bottom(8.0);
    ui.p.fill(a, space::ROUND, c.well);
    if let Some(b) = st.icon(&format!("{BIG}{p}")) {
        let (w, h) = (b.w as f32, b.h as f32);
        let k = (a.w / w).min(a.h / h).min(2.0);
        let r = a.center(w * k, h * k);
        ui.p.image(&b, r, if r.h > a.h - 2.0 && r.w > a.w - 2.0 { space::ROUND } else { space::ROUND.min(r.h * space::ICON) }, 1.0);
    }
    let s = ui.spot(a, &format!("{}: {}", tr("Screenshot"), tr("Draw on it")), space::ROUND, Act::Edit(p.into()));
    s.alt = Act::Open(What::Menu(Menu::Shot(i.id)));
    s.take = Some(i.id);
    // Light over it would only dull the picture.
    s.glow = None;
    let keep = if i.pinned { (g::UNPIN, tr("Unpin")) } else { (g::PIN, tr("Keep")) };
    for (glyph, label, act) in [
        (g::DELETE, tr("Delete"), Act::StashDelete(i.id)),
        (keep.0, keep.1, Act::StashPin(i.id)),
        (g::FOLDER, tr("Show in folder"), Act::Reveal(p.into())),
        (g::EDIT, tr("Draw on it"), Act::Edit(p.into())),
    ] {
        ui.icon_button(foot.cut_right(36.0).center(space::KEY, space::KEY), glyph, label, act);
    }
    foot.cut_right(4.0);
    let size = i.picture.map_or(String::new(), |p| format!("{} × {}", p.w, p.h));
    ui.text(&size, foot, font::SMALL, 400, c.dim);
}
