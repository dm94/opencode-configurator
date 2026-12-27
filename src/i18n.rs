use serde_json::from_str;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// One locale, identified by its index in `LOCALES`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lang(usize);

/// Available languages. Add a language: create `locales/<code>.json` and add a line here.
/// The first entry is the fallback language.
const LOCALES: &[(&str, &str, &str)] = &[
    ("en", "English", include_str!("../locales/en.json")),
    ("es", "Español", include_str!("../locales/es.json")),
    ("fr", "Français", include_str!("../locales/fr.json")),
];

static STRINGS: OnceLock<Vec<BTreeMap<String, String>>> = OnceLock::new();

fn tables() -> &'static Vec<BTreeMap<String, String>> {
    STRINGS.get_or_init(|| {
        LOCALES
            .iter()
            .map(|(_, _, json)| from_str(json).unwrap_or_default())
            .collect()
    })
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

impl Lang {
    pub fn all() -> Vec<Lang> {
        (0..LOCALES.len()).map(Lang).collect()
    }

    pub fn label(self) -> &'static str {
        LOCALES.get(self.0).map(|l| l.1).unwrap_or("English")
    }

    fn from_code_prefix(prefix: &str) -> Option<Lang> {
        let p = prefix.trim().to_lowercase();
        let short = p.split(['_', '-', '.']).next().unwrap_or("").to_string();
        LOCALES
            .iter()
            .position(|(code, _, _)| *code == short)
            .map(Lang)
    }

    /// Language from the system: environment variables first, then the Windows UI language.
    pub fn from_system() -> Lang {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(v) = std::env::var(var)
                && let Some(lang) = Lang::from_code_prefix(&v)
            {
                return lang;
            }
        }
        #[cfg(windows)]
        {
            // LANGID: low 10 bits are the primary language ID.
            let primary = (unsafe { GetUserDefaultUILanguage() } & 0x3ff) as u32;
            let code = match primary {
                0x0a => "es",
                0x09 => "en",
                0x0c => "fr",
                _ => "",
            };
            if let Some(lang) = Lang::from_code_prefix(code) {
                return lang;
            }
        }
        Lang(0)
    }
}

/// Translate a key. Missing keys fall back to the first locale, then to the key itself.
pub fn t(lang: Lang, key: &str) -> &str {
    let tables = tables();
    if let Some(v) = tables.get(lang.0).and_then(|m| m.get(key)) {
        return v.as_str();
    }
    if let Some(v) = tables.first().and_then(|m| m.get(key)) {
        return v.as_str();
    }
    key
}

/// Translate and fill `{0}`, `{1}`, ... placeholders.
pub fn f(lang: Lang, key: &str, args: &[&str]) -> String {
    let mut out = t(lang, key).to_string();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), a);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(s: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let chars: Vec<char> = s.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '{'
                && let Some(end) = chars[i..].iter().position(|c| *c == '}')
            {
                let inner: String = chars[i + 1..i + end].iter().collect();
                if inner.chars().all(|c| c.is_ascii_digit()) && !inner.is_empty() {
                    out.push(inner);
                }
                i += end + 1;
                continue;
            }
            i += 1;
        }
        out.sort();
        out
    }

    #[test]
    fn matches_system_locale_prefix() {
        assert_eq!(Lang::from_code_prefix("es_ES.UTF-8"), Some(Lang(1)));
        assert_eq!(Lang::from_code_prefix("en_US"), Some(Lang(0)));
        assert_eq!(Lang::from_code_prefix("fr_FR"), Some(Lang(2)));
        assert_eq!(Lang::from_code_prefix("de_DE"), None);
    }

    #[test]
    fn formats_placeholders() {
        let en = Lang::all()[0];
        let es = Lang::all()[1];
        assert_eq!(f(en, "status.saved", &["x.json"]), "Saved to x.json");
        assert_eq!(f(es, "status.saved", &["x.json"]), "Guardado en x.json");
        assert_eq!(t(es, "tab.agents"), "Agentes");
        assert_eq!(t(en, "unknown.key"), "unknown.key");
    }

    #[test]
    fn all_locales_have_the_same_keys_and_placeholders() {
        let tables = tables();
        assert!(tables.len() >= 2, "need at least English and Spanish");
        assert!(
            !tables[0].is_empty(),
            "first locale (en.json) is empty or invalid"
        );
        for (i, table) in tables.iter().enumerate().skip(1) {
            let name = LOCALES[i].0;
            for (key, value) in &tables[0] {
                let other = table
                    .get(key)
                    .unwrap_or_else(|| panic!("{name}.json is missing key '{key}'"));
                assert_eq!(
                    placeholders(value),
                    placeholders(other),
                    "{name}.json placeholders differ for '{key}'"
                );
            }
            for key in table.keys() {
                assert!(
                    tables[0].contains_key(key),
                    "{name}.json has extra key '{key}' not in en.json"
                );
            }
        }
    }
}
