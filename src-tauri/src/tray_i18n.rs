//! Tray menu internationalization
//!
//! Everything is auto-generated at compile time by build.rs from the
//! frontend locale files (src/i18n/locales/*/translation.json).
//!
//! The English translation.json is the single source of truth:
//! - TrayStrings struct fields are derived from the English "tray" keys, plus
//!   the notice titles (see `build.rs`)
//! - All languages are auto-discovered from the locales directory
//!
//! To add a new tray menu item:
//! 1. Add the key to en/translation.json under "tray"
//! 2. Add translations to other locale files
//! 3. Update tray.rs to use the new field (e.g., strings.new_field)

use crate::chinese_script::chinese_script_for_locale;
use crate::settings::ChineseScript;
use once_cell::sync::Lazy;
use std::collections::HashMap;

// Include the auto-generated TrayStrings struct and TRANSLATIONS static
include!(concat!(env!("OUT_DIR"), "/tray_translations.rs"));

/// Get localized tray menu strings based on the system locale.
///
/// Lookup order: exact locale → Chinese script/region fallback → language code → English.
pub fn get_tray_translations(locale: Option<String>) -> TrayStrings {
    let normalized = locale
        .as_deref()
        .unwrap_or("en")
        .to_lowercase()
        .replace('_', "-");
    let language = normalized.split('-').next().unwrap_or("en");

    let exact_match = TRANSLATIONS
        .iter()
        .find_map(|(code, strings)| code.eq_ignore_ascii_case(&normalized).then_some(strings));
    let fallback = match chinese_script_for_locale(&normalized) {
        Some(ChineseScript::TraditionalTw | ChineseScript::TraditionalHk) => "zh-TW",
        Some(_) => "zh",
        None => language,
    };

    exact_match
        .or_else(|| TRANSLATIONS.get(fallback))
        .or_else(|| TRANSLATIONS.get("en"))
        .cloned()
        .expect("English translations must exist")
}

/// The language Lalia listens to voice commands in and speaks its phrases in: the one the person
/// speaks ("Idioma que você fala"); under "auto" or a language without commands, the
/// interface's; else Portuguese.
pub fn lingua(s: &crate::settings::AppSettings) -> lalia_core::Lingua {
    lalia_core::Lingua::de_codigo(&s.selected_language)
        .or_else(|| lalia_core::Lingua::de_codigo(&s.app_language))
        .unwrap_or_default()
}

/// The phrases Lalia speaks (Lia, revision, dictation), in [`lingua`]: keys of the "tray" section
/// of the translation files, like the tray menu's.
pub fn falas(s: &crate::settings::AppSettings) -> TrayStrings {
    get_tray_translations(Some(lingua(s).codigo().to_string()))
}

/// Um seletor manda em tudo: ao trocar o idioma do aplicativo, o "Idioma que você fala" vai junto
/// se estava igual ao idioma antigo do aplicativo. Devolve o novo valor dele, ou `None` se fica.
pub fn idioma_que_segue_o_app(
    selecionado: &str,
    app_antigo: &str,
    app_novo: &str,
) -> Option<String> {
    let atual = lalia_core::Lingua::de_codigo(selecionado)?;
    (lalia_core::Lingua::de_codigo(app_antigo) == Some(atual))
        .then(|| lalia_core::Lingua::de_codigo(app_novo))
        .flatten()
        .filter(|novo| *novo != atual)
        .map(|novo| novo.codigo().to_string())
}

#[cfg(test)]
mod tests {
    use super::{get_tray_translations, idioma_que_segue_o_app, TRANSLATIONS};

    #[test]
    fn o_idioma_falado_segue_o_do_app() {
        let segue = idioma_que_segue_o_app;
        // estavam iguais: vai junto
        assert_eq!(segue("pt", "pt-BR", "en"), Some("en".into()));
        assert_eq!(segue("en", "en", "pt"), Some("pt".into()));
        // já era o novo, ou o usuário escolheu outro idioma de propósito: não muda
        assert_eq!(segue("en", "en", "en-US"), None);
        assert_eq!(segue("en", "pt", "en"), None);
        assert_eq!(segue("pt", "en", "pt"), None);
        // "auto" e idioma sem comandos ficam como estão; app num idioma sem comandos também
        assert_eq!(segue("auto", "pt", "en"), None);
        assert_eq!(segue("fr", "fr", "en"), None);
        assert_eq!(segue("pt", "pt", "de"), None);
    }

    #[test]
    fn resolves_locale_fallbacks() {
        for (locale, expected) in [
            ("pt", "pt"),
            ("pt-BR", "pt"),
            ("PT_br", "pt"),
            ("en-US", "en"),
            ("fr-FR", "en"),
            ("zh-Hant-TW", "en"),
            ("xx-YY", "en"),
        ] {
            assert_eq!(
                format!("{:?}", get_tray_translations(Some(locale.into()))),
                format!("{:?}", TRANSLATIONS[expected]),
                "{locale} should resolve to {expected}"
            );
        }
    }
}
