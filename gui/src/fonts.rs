//! Inter (variable, embedded) as a few families that differ only in their variation
//! coordinates, with egui's bundled fonts behind each one for missing glyphs. Nothing
//! is read from the Windows font folder. `Monospace` stays egui's own.

use crate::theme::{FAMILY_DISPLAY, FAMILY_MEDIUM, FAMILY_SEMIBOLD};
use eframe::egui::{Context, FontData, FontDefinitions, FontFamily, FontTweak};
use eframe::epaint::text::{Blob, VariationCoords};
use std::sync::Arc;

/// Inter 4 with the `opsz` (14..32) and `wght` (100..900) axes, SIL OFL 1.1
/// (`assets/Inter-OFL.txt`).
static INTER: &[u8] = include_bytes!("../assets/Inter-opsz-wght.ttf");

/// Regular is egui's `Proportional`, so plain egui text (text fields) is Inter too.
const REGULAR: &str = "inter-400";

pub fn definitions() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    // One blob for every family: the file is in the program once and parsed per face.
    let blob: Blob = Arc::new(INTER);
    // opsz is never derived from the size, so each family pins it: 14 for text, 32 for
    // the two large display roles.
    for (key, wght, opsz, family) in [
        (REGULAR, 400.0, 14.0, FontFamily::Proportional),
        (FAMILY_MEDIUM, 500.0, 14.0, FontFamily::Name(FAMILY_MEDIUM.into())),
        (FAMILY_SEMIBOLD, 600.0, 14.0, FontFamily::Name(FAMILY_SEMIBOLD.into())),
        (FAMILY_DISPLAY, 700.0, 32.0, FontFamily::Name(FAMILY_DISPLAY.into())),
    ] {
        let data = FontData::from_blob(blob.clone(), 0).tweak(FontTweak {
            coords: VariationCoords::new([(b"wght", wght), (b"opsz", opsz)]),
            ..Default::default()
        });
        defs.font_data.insert(key.into(), Arc::new(data));
        let mut chain = vec![key.to_owned()];
        chain.extend(fallback.iter().cloned());
        defs.families.insert(family, chain);
    }
    defs
}

pub fn install(ctx: &Context) {
    ctx.set_fonts(definitions());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::ALL;
    use eframe::egui::FontId;
    use eframe::epaint::text::{Fonts, TextOptions};

    /// Every character the window can show from its string table has a glyph in Inter
    /// or in the fallback behind it, in every family.
    #[test]
    fn every_string_has_glyphs() {
        let mut fonts = Fonts::new(TextOptions::default(), definitions());
        let families = [
            FontFamily::Proportional,
            FontFamily::Name(FAMILY_MEDIUM.into()),
            FontFamily::Name(FAMILY_SEMIBOLD.into()),
            FontFamily::Name(FAMILY_DISPLAY.into()),
        ];
        let mut missing = Vec::new();
        for &s in ALL {
            for text in [s.pt(), s.en()] {
                for c in text.chars().filter(|c| !c.is_whitespace()) {
                    for f in &families {
                        if !fonts.has_glyph(&FontId::new(14.0, f.clone()), c) {
                            missing.push(format!("{s:?}: {c:?} (U+{:04X}) in {f:?}", c as u32));
                        }
                    }
                }
            }
        }
        missing.dedup();
        assert!(missing.is_empty(), "{}", missing.join("\n"));
    }

    /// The text families come from Inter itself, not from the fallback.
    #[test]
    fn inter_is_first_in_every_family() {
        let defs = definitions();
        for (family, key) in [
            (FontFamily::Proportional, REGULAR),
            (FontFamily::Name(FAMILY_MEDIUM.into()), FAMILY_MEDIUM),
            (FontFamily::Name(FAMILY_SEMIBOLD.into()), FAMILY_SEMIBOLD),
            (FontFamily::Name(FAMILY_DISPLAY.into()), FAMILY_DISPLAY),
        ] {
            assert_eq!(defs.families[&family].first().map(String::as_str), Some(key));
        }
        assert!(!defs.families[&FontFamily::Monospace].iter().any(|k| k.starts_with("inter")));
    }
}
