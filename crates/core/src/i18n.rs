//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    En,
    Pl,
    Es,
}
impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Pl => "pl",
            Lang::Es => "es",
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(Lang::En as u8);

pub fn set(l: Lang) {
    LANG.store(l as u8, Ordering::Relaxed);
}
pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::Pl,
        2 => Lang::Es,
        _ => Lang::En,
    }
}

type Table = HashMap<&'static str, &'static str>;
fn read(text: &'static str) -> Table {
    text.lines().filter_map(|l| l.split_once(" = ")).collect()
}
fn polish() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| read(include_str!("pl.txt")))
}
fn spanish() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| read(include_str!("es.txt")))
}

pub fn tr(en: &'static str) -> &'static str {
    let table = match lang() {
        Lang::En => return en,
        Lang::Pl => polish(),
        Lang::Es => spanish(),
    };
    table.get(en).copied().unwrap_or(en)
}
/// Is there a translation to every language?
pub fn known(en: &str) -> bool {
    polish().contains_key(en) && spanish().contains_key(en)
}

/// `n` of something, with the forms of each language:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], ["aplicación", "aplicaciones"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], es: [&str; 2]) -> String {
    let word = match (lang(), n, n % 10, n % 100) {
        (Lang::Pl, 1, ..) => pl[0],
        (Lang::Pl, _, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
        (Lang::Pl, ..) => pl[2],
        (Lang::Es, 1, ..) => es[0],
        (Lang::Es, ..) => es[1],
        (Lang::En, 1, ..) => one,
        (Lang::En, ..) => many,
    };
    format!("{n} {word}")
}
/// A number the way it is written here: `1.5` or `1,5`.
pub fn decimals(s: String) -> String {
    if lang() == Lang::En {
        s
    } else {
        s.replace('.', ",")
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_ES: [&str; 12] = ["Enero", "Febrero", "Marzo", "Abril", "Mayo", "Junio", "Julio", "Agosto", "Septiembre", "Octubre", "Noviembre", "Diciembre"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const DAYS_ES: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const SHORT_ES: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];

pub fn weekday(w: usize) -> &'static str {
    match lang() {
        Lang::En => DAYS[w % 7],
        Lang::Pl => DAYS_PL[w % 7],
        Lang::Es => DAYS_ES[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match lang() {
        Lang::En => &DAYS[w % 7][..3],
        Lang::Pl => SHORT_PL[w % 7],
        Lang::Es => SHORT_ES[w % 7],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        Lang::En => MONTHS[i],
        Lang::Pl => MONTHS_PL_NOM[i],
        Lang::Es => MONTHS_ES[i],
    }
}
/// Words of others for a single line. What takes up space without being seen, such as a line break, counts as one space.
pub fn one_line(s: &str) -> String {
    let unseen = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '\u{2800}' | '\u{3164}' | '\u{115F}' | '\u{1160}' | '\u{FFA0}');
    s.split(unseen).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}
/// Names of days are written small in Polish and Spanish, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `jueves, 24 de diciembre`.
pub fn long_date(d: crate::date::Date) -> String {
    let (i, day) = ((d.m.max(1) as usize - 1) % 12, weekday(d.weekday()));
    match lang() {
        Lang::En => format!("{day}, {} {}", MONTHS[i], d.d),
        Lang::Pl => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        Lang::Es => format!("{day}, {} de {}", d.d, MONTHS_ES[i].to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nothing_unseen_makes_a_line_longer() {
        assert_eq!(one_line("Ana on X\r\n\r\n  second\tline"), "Ana on X second line");
        assert_eq!(one_line("Nuptials   \u{2800}\u{3164}\u{A0}"), "Nuptials");
        assert_eq!((one_line(" \n"), one_line("👩\u{200D}🚀 ok")), (String::new(), "👩\u{200D}🚀 ok".into()));
    }
    #[test]
    fn plurals_and_dates() {
        let f = |n| plural(n, "file", "files", ["plik", "pliki", "plików"], ["archivo", "archivos"]);
        let eve = crate::date::Date::new(2026, 12, 24);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set(Lang::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(eve), "czwartek, 24 grudnia");
        set(Lang::Es);
        assert_eq!([f(0), f(1), f(21)], ["0 archivos", "1 archivo", "21 archivos"].map(String::from));
        assert_eq!((long_date(eve), decimals("1.5".into())), ("jueves, 24 de diciembre".into(), "1,5".into()));
        assert_eq!((tr("Settings"), lang().code()), ("Configuración", "es"));
        set(Lang::En);
        assert_eq!((long_date(eve), decimals("1.5".into())), ("Thursday, December 24".into(), "1.5".into()));
    }
    #[test]
    fn languages_have_the_same_texts() {
        assert_eq!(polish().len(), spanish().len());
        for (en, pl) in polish() {
            let es = spanish().get(en).unwrap_or_else(|| panic!("not in Spanish: {en}"));
            for t in [pl, es] {
                assert!(!t.trim().is_empty() && t.matches("{}").count() == en.matches("{}").count(), "{en}: {t}");
            }
        }
    }
}
