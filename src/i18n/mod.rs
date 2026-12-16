//! Internationalization (English and Turkish) with system locale auto-detection.

pub mod en;
pub mod tr;

use chrono::Weekday;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    #[default]
    En,
    Tr,
}

pub fn detect_system_lang() -> Lang {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let low = val.trim().to_ascii_lowercase();
            if low.starts_with("tr") {
                return Lang::Tr;
            }
            if !low.is_empty() && low != "c" && low != "posix" {
                return Lang::En;
            }
        }
    }
    Lang::En
}

pub fn resolve_lang(cfg_lang: &str) -> Lang {
    match cfg_lang.trim().to_ascii_lowercase().as_str() {
        "tr" | "tr-tr" | "turkish" | "türkçe" => Lang::Tr,
        "en" | "en-us" | "en-gb" | "english" => Lang::En,
        _ => detect_system_lang(),
    }
}

pub fn t(lang: Lang, key: &'static str) -> &'static str {
    match lang {
        Lang::En => en::lookup(key).unwrap_or(key),
        Lang::Tr => tr::lookup(key).or_else(|| en::lookup(key)).unwrap_or(key),
    }
}

pub fn weekday_short(lang: Lang, w: Weekday) -> &'static str {
    match (lang, w) {
        (Lang::Tr, Weekday::Mon) => "Pzt",
        (Lang::Tr, Weekday::Tue) => "Sal",
        (Lang::Tr, Weekday::Wed) => "Çar",
        (Lang::Tr, Weekday::Thu) => "Per",
        (Lang::Tr, Weekday::Fri) => "Cum",
        (Lang::Tr, Weekday::Sat) => "Cmt",
        (Lang::Tr, Weekday::Sun) => "Paz",
        (Lang::En, Weekday::Mon) => "Mon",
        (Lang::En, Weekday::Tue) => "Tue",
        (Lang::En, Weekday::Wed) => "Wed",
        (Lang::En, Weekday::Thu) => "Thu",
        (Lang::En, Weekday::Fri) => "Fri",
        (Lang::En, Weekday::Sat) => "Sat",
        (Lang::En, Weekday::Sun) => "Sun",
    }
}

pub fn weekday_headers(lang: Lang) -> [&'static str; 7] {
    match lang {
        Lang::Tr => ["Pt", "Sa", "Ça", "Pe", "Cu", "Ct", "Pz"],
        Lang::En => ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
    }
}

pub fn month_name(lang: Lang, month: u32) -> &'static str {
    match (lang, month) {
        (Lang::Tr, 1) => "Ocak",
        (Lang::Tr, 2) => "Şubat",
        (Lang::Tr, 3) => "Mart",
        (Lang::Tr, 4) => "Nisan",
        (Lang::Tr, 5) => "Mayıs",
        (Lang::Tr, 6) => "Haziran",
        (Lang::Tr, 7) => "Temmuz",
        (Lang::Tr, 8) => "Ağustos",
        (Lang::Tr, 9) => "Eylül",
        (Lang::Tr, 10) => "Ekim",
        (Lang::Tr, 11) => "Kasım",
        (Lang::Tr, 12) => "Aralık",
        (_, 1) => "January",
        (_, 2) => "February",
        (_, 3) => "March",
        (_, 4) => "April",
        (_, 5) => "May",
        (_, 6) => "June",
        (_, 7) => "July",
        (_, 8) => "August",
        (_, 9) => "September",
        (_, 10) => "October",
        (_, 11) => "November",
        (_, 12) => "December",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_language_resolution() {
        assert_eq!(resolve_lang("tr"), Lang::Tr);
        assert_eq!(resolve_lang("tr-TR"), Lang::Tr);
        assert_eq!(resolve_lang("en"), Lang::En);
        assert_eq!(t(Lang::Tr, "panel.controls"), "Hızlı Kontroller");
        assert_eq!(t(Lang::En, "panel.controls"), "Quick Controls");
    }
}
