use std::collections::BTreeMap;
use std::sync::OnceLock;
use windows::Win32::Globalization::GetUserDefaultLocaleName;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Locale {
    English,
    Polish,
}

impl Locale {
    pub fn select(code: &str) -> Self {
        if code.is_empty() || code.eq_ignore_ascii_case("system") {
            static SYSTEM: OnceLock<Locale> = OnceLock::new();
            return *SYSTEM.get_or_init(|| {
                let mut name = [0; 85];
                // SAFETY: The buffer is writable and its length is passed by the binding.
                let length = unsafe { GetUserDefaultLocaleName(&mut name) };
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
        if code
            .split(['-', '_'])
            .next()
            .is_some_and(|part| part.eq_ignore_ascii_case("pl"))
        {
            Self::Polish
        } else {
            Self::English
        }
    }

    pub fn text(self, english: &str) -> &str {
        if self == Self::Polish {
            static POLISH: OnceLock<BTreeMap<String, String>> = OnceLock::new();
            let catalog = POLISH.get_or_init(|| {
                serde_json::from_str(include_str!("../../locales/pl.json"))
                    .expect("the embedded Polish language catalog is valid JSON")
            });
            if let Some(text) = catalog.get(english) {
                return text;
            }
        }
        english
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localizes_host_language_and_preserves_english_fallback() {
        assert_eq!(
            Locale::select("PL-pl").text("Create fence"),
            "Utwórz ogrodzenie"
        );
        assert_eq!(Locale::select("en").text("Create fence"), "Create fence");
        assert_eq!(Locale::select("fr").text("Create fence"), "Create fence");
        assert_eq!(
            Locale::select("pl").text("Untranslated term"),
            "Untranslated term"
        );
    }
}
