use std::collections::BTreeMap;
use std::sync::OnceLock;
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};

struct Catalog {
    code: &'static str,
    name: &'static str,
    json: &'static str,
    text: OnceLock<BTreeMap<String, String>>,
}

macro_rules! catalogs {
    ($($code:literal => $name:literal),+ $(,)?) => {
        static CATALOGS: [Catalog; [$($code),+].len()] = [$(Catalog {
            code: $code,
            name: $name,
            json: include_str!(concat!("../../locales/", $code, ".json")),
            text: OnceLock::new(),
        }),+];
    };
}

// US English is the source language. These tags match the other RustyFiles choices.
catalogs!(
    "af" => "Afrikaans",
    "ar" => "العربية",
    "be-BY" => "Беларуская",
    "bg" => "Български",
    "ca" => "Català",
    "cs-CZ" => "Čeština",
    "da" => "Dansk",
    "de-DE" => "Deutsch",
    "el" => "Ελληνικά",
    "en-GB" => "English (United Kingdom)",
    "es-419" => "Español (Latinoamérica)",
    "es-ES" => "Español (España)",
    "fa-IR" => "فارسی",
    "fi-FI" => "Suomi",
    "fil-PH" => "Filipino",
    "fr-FR" => "Français",
    "he-IL" => "עברית",
    "hi-IN" => "हिन्दी",
    "hr-HR" => "Hrvatski",
    "hu-HU" => "Magyar",
    "hy-AM" => "Հայերեն",
    "id-ID" => "Bahasa Indonesia",
    "it-IT" => "Italiano",
    "ja-JP" => "日本語",
    "ka" => "ქართული",
    "km-KH" => "ខ្មែរ",
    "ko-KR" => "한국어",
    "lt-LT" => "Lietuvių",
    "lv-LV" => "Latviešu",
    "ms-MY" => "Bahasa Melayu",
    "nb-NO" => "Norsk bokmål",
    "nl-NL" => "Nederlands",
    "pl-PL" => "Polski",
    "pt-BR" => "Português (Brasil)",
    "pt-PT" => "Português (Portugal)",
    "ro-RO" => "Română",
    "ru-RU" => "Русский",
    "sk-SK" => "Slovenčina",
    "sq-AL" => "Shqip",
    "sr-Cyrl" => "Српски",
    "sv-SE" => "Svenska",
    "ta" => "தமிழ்",
    "th-TH" => "ไทย",
    "tr" => "Türkçe",
    "uk-UA" => "Українська",
    "vi" => "Tiếng Việt",
    "zh-Hans" => "简体中文",
    "zh-Hant" => "繁體中文",
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Locale(Option<usize>);

impl Locale {
    pub fn choices() -> impl Iterator<Item = (&'static str, &'static str)> {
        std::iter::once(("en", "English (United States)"))
            .chain(CATALOGS.iter().map(|catalog| (catalog.code, catalog.name)))
    }

    pub fn code(self) -> &'static str {
        self.0.map_or("en", |index| CATALOGS[index].code)
    }

    pub fn select(code: &str) -> Self {
        let code = code.trim();
        if code.is_empty() || code.eq_ignore_ascii_case("system") {
            static SYSTEM: OnceLock<Locale> = OnceLock::new();
            return *SYSTEM.get_or_init(|| {
                let mut name = [0; 85];
                // SAFETY: The binding passes the length of the writable buffer, and
                // the default UI language identifier can be used as a locale ID.
                let length = unsafe {
                    LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), Some(&mut name), 0)
                };
                let code = usize::try_from(length)
                    .ok()
                    .and_then(|length| name.get(..length.saturating_sub(1)))
                    .map(String::from_utf16_lossy);
                Self::from_code(code.as_deref().unwrap_or_default())
            });
        }
        Self::from_code(code)
    }

    fn from_code(code: &str) -> Self {
        let tag = code.replace('_', "-").to_ascii_lowercase();
        let mut parts = tag.split('-');
        let language = parts.next().unwrap_or_default();
        let exact = |code: &str| {
            CATALOGS
                .iter()
                .position(|catalog| catalog.code.eq_ignore_ascii_case(code))
        };
        if let Some(index) = exact(&tag) {
            return Self(Some(index));
        }
        let preferred = match language {
            "en" => return Self(None),
            "es" => "es-419",
            "iw" => "he-IL",
            "no" | "nn" => "nb-NO",
            "pt" => "pt-PT",
            "tl" => "fil-PH",
            "zh" if parts.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo")) => "zh-Hant",
            "zh" => "zh-Hans",
            _ => {
                return Self(
                    CATALOGS
                        .iter()
                        .position(|catalog| catalog.code.split('-').next() == Some(language)),
                );
            }
        };
        Self(exact(preferred))
    }

    pub fn text(self, english: &str) -> &str {
        let Some(index) = self.0 else {
            return english;
        };
        CATALOGS[index]
            .text
            .get_or_init(|| {
                serde_json::from_str(CATALOGS[index].json)
                    .expect("the embedded language catalog is valid JSON")
            })
            .get(english)
            .map_or(english, String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_regional_variants_and_falls_back_to_english() {
        assert_eq!(
            Locale::select("PL_pl").text("Create fence"),
            "Utwórz ogrodzenie"
        );
        assert_eq!(Locale::select("zh-TW"), Locale::select("zh-Hant"));
        assert_eq!(Locale::select("zh-CN"), Locale::select("zh-Hans"));
        assert_ne!(Locale::select("pt-BR"), Locale::select("pt-PT"));
        assert_ne!(Locale::select("es-419"), Locale::select("es-ES"));
        assert_eq!(Locale::select("de-AT"), Locale::select("de-DE"));
        assert_eq!(Locale::select("en").text("Create fence"), "Create fence");
        assert_eq!(
            Locale::select("unknown").text("Create fence"),
            "Create fence"
        );
        assert_eq!(
            Locale::select("pl").text("Untranslated term"),
            "Untranslated term"
        );
    }

    #[test]
    fn every_host_locale_has_translated_settings_and_menus() {
        assert_eq!(Locale::choices().count(), 49);
        let keys = [
            "About",
            "Appearance",
            "Creator",
            "Create fence",
            "Desktop",
            "Hide grouped desktop files using Windows attributes",
            "Hide grouped RustyFiles desktop icons",
            "Language",
            "Layouts and backups",
            "License",
            "Show hidden files",
            "Source code",
            "Version",
            "Welcome to RustyFences",
            "Run introduction",
            "Your settings and fences stay as they are.",
            "Group files automatically",
            "Create all fences",
            "This preview uses sample files.",
            "No ungrouped files were found.",
            "Folders",
            "Start with Windows",
        ];
        let expected = Locale::select("pl-PL").0.unwrap();
        let expected =
            serde_json::from_str::<BTreeMap<String, String>>(CATALOGS[expected].json).unwrap();
        for (index, catalog) in CATALOGS.iter().enumerate() {
            let locale = Locale::select(catalog.code);
            assert_eq!(locale, Locale(Some(index)), "{}", catalog.code);
            let has_localized_text = keys.iter().any(|&key| locale.text(key) != key);
            assert!(
                has_localized_text || catalog.code == "en-GB",
                "{}",
                catalog.code
            );
            let translations = catalog.text.get().unwrap();
            assert!(translations.keys().eq(expected.keys()), "{}", catalog.code);
            for key in keys {
                assert!(
                    translations.get(key).is_some_and(|text| !text.is_empty()),
                    "{}: {key}",
                    catalog.code
                );
            }
        }
    }
}
