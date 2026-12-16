//! Supported user-interface languages and the choice among them.

/// A language the user interface is translated into.
#[derive(Debug, PartialEq, Eq)]
pub struct Language {
    /// Tag naming the translation (and its folder).
    pub tag: &'static str,
    /// The language's name in that language.
    pub native_name: &'static str,
    /// Written from right to left.
    pub rtl: bool,
}

const fn language(tag: &'static str, native_name: &'static str) -> Language {
    Language {
        tag,
        native_name,
        rtl: false,
    }
}

/// Supported languages. The first one, English, is the source language and the fallback.
pub const LANGUAGES: [Language; 13] = [
    language("en", "English"),
    language("fr", "Français"),
    language("es", "Español"),
    language("pt", "Português"),
    language("de", "Deutsch"),
    language("it", "Italiano"),
    Language {
        tag: "ar",
        native_name: "العربية",
        rtl: true,
    },
    language("zh-Hans", "简体中文"),
    language("hi", "हिन्दी"),
    language("ru", "Русский"),
    language("tr", "Türkçe"),
    language("nl", "Nederlands"),
    language("ja", "日本語"),
];

/// Maps the device's ordered locale list (BCP-47 tags such as `fr-CA`) to a supported language:
/// the first locale that matches wins, and English is used when none does.
pub fn negotiate<'a>(system_tags: impl IntoIterator<Item = &'a str>) -> &'static Language {
    system_tags
        .into_iter()
        .find_map(match_tag)
        .unwrap_or(&LANGUAGES[0])
}

/// The language to use: the user's choice when it is a supported tag, otherwise the device's.
pub fn resolve<'a>(
    choice: Option<&str>,
    system_tags: impl IntoIterator<Item = &'a str>,
) -> &'static Language {
    choice
        .and_then(|tag| LANGUAGES.iter().find(|language| language.tag == tag))
        .unwrap_or_else(|| negotiate(system_tags))
}

/// Matches one locale tag on its language, ignoring the region (`pt-BR` is Portuguese).
/// Chinese is the exception: only the simplified script is translated.
fn match_tag(tag: &str) -> Option<&'static Language> {
    // POSIX locales look like `fr_FR.UTF-8@euro`.
    let tag = tag.split(['.', '@']).next()?;
    let mut subtags = tag.split(['-', '_']).map(str::to_ascii_lowercase);
    let primary = subtags.next()?;
    if primary == "zh" {
        let rest: Vec<String> = subtags.collect();
        let has = |wanted: &[&str]| rest.iter().any(|subtag| wanted.contains(&subtag.as_str()));
        let simplified = has(&["hans"]) || !has(&["hant", "tw", "hk", "mo"]);
        return simplified.then(|| LANGUAGES.iter().find(|language| language.tag == "zh-Hans"))?;
    }
    LANGUAGES.iter().find(|language| language.tag == primary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(tags: &[&str]) -> &'static str {
        negotiate(tags.iter().copied()).tag
    }

    #[test]
    fn regional_variants_map_to_their_language() {
        assert_eq!(pick(&["fr-CA"]), "fr");
        assert_eq!(pick(&["pt-BR"]), "pt");
        assert_eq!(pick(&["de-CH"]), "de");
        assert_eq!(pick(&["es-419"]), "es");
        assert_eq!(pick(&["ar-EG"]), "ar");
        assert_eq!(pick(&["EN-gb"]), "en");
    }

    #[test]
    fn separators_and_posix_suffixes_are_accepted() {
        assert_eq!(pick(&["fr_FR"]), "fr");
        assert_eq!(pick(&["nl_NL.UTF-8"]), "nl");
        assert_eq!(pick(&["ja_JP.UTF-8@cjk"]), "ja");
    }

    #[test]
    fn only_simplified_chinese_is_supported() {
        assert_eq!(pick(&["zh-Hans-CN"]), "zh-Hans");
        assert_eq!(pick(&["zh-CN"]), "zh-Hans");
        assert_eq!(pick(&["zh-SG"]), "zh-Hans");
        assert_eq!(pick(&["zh"]), "zh-Hans");
        assert_eq!(pick(&["zh-Hans-TW"]), "zh-Hans");
        assert_eq!(pick(&["zh-TW"]), "en");
        assert_eq!(pick(&["zh-Hant"]), "en");
        assert_eq!(pick(&["zh-Hant-HK"]), "en");
    }

    #[test]
    fn unknown_or_missing_locales_fall_back_to_english() {
        assert_eq!(pick(&[]), "en");
        assert_eq!(pick(&[""]), "en");
        assert_eq!(pick(&["sv-SE"]), "en");
        assert_eq!(pick(&["iw-IL"]), "en");
        assert_eq!(pick(&["???"]), "en");
    }

    #[test]
    fn the_first_supported_preference_wins() {
        assert_eq!(pick(&["sv-SE", "it-IT", "fr-FR"]), "it");
        assert_eq!(pick(&["zh-TW", "ru"]), "ru");
    }

    #[test]
    fn a_valid_choice_overrides_the_device() {
        assert_eq!(resolve(Some("tr"), ["fr-FR"]).tag, "tr");
        assert_eq!(resolve(Some("xx"), ["hi-IN"]).tag, "hi");
        assert_eq!(resolve(None, ["hi-IN"]).tag, "hi");
        assert!(resolve(Some("ar"), ["en"]).rtl);
    }
}
