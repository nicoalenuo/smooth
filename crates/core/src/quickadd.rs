//! How long a timer is to run and how loud something is to be, the way people write it.

/// `25`, `10m`, `1h 30m`, `90s`, `1:30` → seconds.
pub fn duration(text: &str) -> Option<i64> {
    let t = text.trim().to_lowercase();
    if let Ok(m) = t.parse::<i64>() {
        return (1..=1440).contains(&m).then(|| m * 60);
    }
    if let Some((m, s)) = t.split_once(':') {
        let v = m.trim().parse::<i64>().ok()?.checked_mul(60)?.checked_add(s.trim().parse().ok()?)?;
        return (v > 0 && v <= DAY_MAX).then_some(v);
    }
    let (mut total, mut num) = (0i64, String::new());
    let mut unit = String::new();
    let mut flush = |num: &mut String, unit: &mut String| -> Option<()> {
        if num.is_empty() && unit.is_empty() {
            return Some(());
        }
        let k = match unit.as_str() {
            "h" | "hr" | "hrs" | "hour" | "hours" | "hora" | "horas" | "godz" | "g" | "godzina" | "godzinę" | "godziny" | "godzin" => 3600,
            "m" | "min" | "mins" | "minute" | "minutes" | "minut" | "minuta" | "minutę" | "minuty" | "minuto" | "minutos" => 60,
            "s" | "sec" | "secs" | "second" | "seconds" | "sek" | "sekund" | "sekunda" | "sekundę" | "sekundy" | "seg" | "segundo" | "segundos" => 1,
            _ => return None,
        };
        let secs = (num.replace(',', ".").parse::<f64>().ok()? * k as f64).round();
        if !(0.0..=DAY_MAX as f64).contains(&secs) {
            return None;
        }
        total = total.checked_add(secs as i64)?;
        num.clear();
        unit.clear();
        Some(())
    };
    let mut last = ' ';
    for c in t.chars() {
        let before = std::mem::replace(&mut last, c);
        if c.is_ascii_digit() {
            if !unit.is_empty() {
                flush(&mut num, &mut unit)?;
            } else if !num.is_empty() && before.is_whitespace() {
                return None;
            }
            num.push(c);
        } else if matches!(c, '.' | ',') && !num.is_empty() && unit.is_empty() {
            // "1.5h", or "2,5 min" the way it is written in Polish and Spanish.
            num.push(c);
        } else if c.is_alphabetic() {
            unit.push(c);
        } else if !c.is_whitespace() && !num.is_empty() && unit.is_empty() {
            // "5-10 min" is not 510 of them.
            return None;
        }
    }
    flush(&mut num, &mut unit)?;
    (total > 0 && total <= DAY_MAX).then_some(total)
}
const DAY_MAX: i64 = 86_400;

/// `volume 30`, `volume 30%` → what is to be set, and to how much of it.
pub fn level(text: &str) -> Option<(&str, f32)> {
    let (what, n) = text.trim().trim_end_matches('%').trim_end().rsplit_once(char::is_whitespace)?;
    let n = n.parse::<u8>().ok().filter(|n| *n <= 100)?;
    Some((what.trim(), n as f32 / 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn levels() {
        assert_eq!(level("volume 30"), Some(("volume", 0.3)));
        assert_eq!(level(" screen light  100 % "), Some(("screen light", 1.0)));
        assert_eq!([level("volume"), level("30"), level("volume 101"), level("volume -3"), level("volume 3 x")], [None; 5]);
    }
    #[test]
    fn durations() {
        for (s, v) in [
            ("25", 1500),
            ("10m", 600),
            ("1h 30m", 5400),
            ("1h30", 0),
            ("90s", 90),
            ("1:30", 90),
            ("5 min", 300),
            ("1 hora 30 minutos", 5400),
            ("0", 0),
            ("abc", 0),
            ("99999999999999999999h", 0),
            ("1.5h", 5400),
            ("2,5 min", 150),
            ("0.5 h 10m", 2400),
            ("1..5h", 0),
            ("1.5", 0),
            ("5-10 min", 0),
            ("5/10m", 0),
            ("1 30m", 0),
            ("1h, 30m", 5400),
            ("5 m", 300),
            ("5m!", 300),
            ("1 minute", 60),
            ("30 seconds", 30),
            ("2 hrs 1 segundo", 7201),
        ] {
            assert_eq!(duration(s).unwrap_or(0), v, "{s}");
        }
    }
}
