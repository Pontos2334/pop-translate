//! Headless tests for the locally patched GPUI text backend, using tiny original fonts.
#![cfg(feature = "ui-tests")]

use anyhow::Result;
use gpui_kit::{
    FontFallbacks, FontId, FontRun, FontStyle, FontWeight, PlatformTextSystem, font, px,
};
use gpui_wgpu::CosmicTextSystem;
use std::borrow::Cow;

const FAMILY: &str = "Pop Translate Test";
const REGULAR: &[u8] = include_bytes!("fixtures/fonts/Regular.ttf");
const BOLD: &[u8] = include_bytes!("fixtures/fonts/Bold.ttf");
const ITALIC: &[u8] = include_bytes!("fixtures/fonts/Italic.ttf");
const BOLD_ITALIC: &[u8] = include_bytes!("fixtures/fonts/BoldItalic.ttf");
const FALLBACK: &[u8] = include_bytes!("fixtures/fonts/Fallback.ttf");
const NON_LATIN: &[u8] = include_bytes!("fixtures/fonts/NonLatin.ttf");

fn text_system(fonts: &[&'static [u8]]) -> Result<CosmicTextSystem> {
    let system = CosmicTextSystem::new_without_system_fonts(FAMILY);
    system.add_fonts(fonts.iter().map(|bytes| Cow::Borrowed(*bytes)).collect())?;
    Ok(system)
}

#[test]
fn family_resolution_loads_only_requested_faces_and_reuses_them() -> Result<()> {
    // Deliberately put regular last. Eager family loading allocates its FontId
    // after the other three faces, even though none was requested yet.
    let system = text_system(&[BOLD_ITALIC, ITALIC, BOLD, REGULAR])?;
    for (index, request, expected_weight, expected_style) in [
        (0, font(FAMILY), FontWeight::NORMAL, FontStyle::Normal),
        (1, font(FAMILY).bold(), FontWeight::BOLD, FontStyle::Normal),
        (
            2,
            font(FAMILY).italic(),
            FontWeight::NORMAL,
            FontStyle::Italic,
        ),
        (
            3,
            font(FAMILY).bold().italic(),
            FontWeight::BOLD,
            FontStyle::Italic,
        ),
    ] {
        let id = system.font_id(&request)?;
        assert_eq!(id, FontId(index), "loaded an unrequested family face");
        assert_eq!(system.font_id(&request)?, id);
        assert_eq!(
            system.font_weight_and_style(id)?,
            (expected_weight, expected_style)
        );
        assert!(system.glyph_for_char(id, 'm').is_some());
        assert!(system.font_metrics(id).units_per_em > 0);
    }
    Ok(())
}

#[test]
fn adding_a_face_invalidates_family_metadata_without_invalidating_existing_ids() -> Result<()> {
    let system = text_system(&[REGULAR])?;
    let regular = system.font_id(&font(FAMILY))?;
    assert_eq!(system.font_id(&font(FAMILY).bold())?, regular);
    system.add_fonts(vec![Cow::Borrowed(BOLD)])?;
    let bold = system.font_id(&font(FAMILY).bold())?;
    assert_ne!(bold, regular);
    assert_eq!(system.font_id(&font(FAMILY))?, regular);
    assert_eq!(system.font_weight_and_style(bold)?.0, FontWeight::BOLD);
    assert!(system.glyph_for_char(regular, 'm').is_some());
    Ok(())
}

#[test]
fn explicit_fallbacks_keep_their_order_and_ignore_missing_or_ineligible_families() -> Result<()> {
    let system = text_system(&[BOLD, REGULAR, FALLBACK, NON_LATIN])?;
    let mut request = font(FAMILY);
    request.fallbacks = Some(FontFallbacks::from_fonts(vec![
        "Missing Test Font".into(),
        "Pop Translate NonLatin".into(),
        "Pop Translate Fallback".into(),
    ]));
    let primary = system.font_id(&request)?;
    let fallback = system.font_id(&font("Pop Translate Fallback"))?;
    assert_ne!(primary, fallback);
    let text = "A中";
    let layout = system.layout_line(
        text,
        px(15.),
        &[FontRun {
            len: text.len(),
            font_id: primary,
        }],
    );
    assert!(layout.runs.iter().any(|run| run.font_id == fallback));
    assert!(
        layout
            .runs
            .iter()
            .flat_map(|run| &run.glyphs)
            .all(|glyph| glyph.id.0 != 0)
    );
    assert_eq!(system.font_id(&request)?, primary);
    Ok(())
}

#[test]
fn rejecting_a_non_latin_primary_keeps_its_glyphs_available_for_unicode_fallback() -> Result<()> {
    let system = text_system(&[REGULAR, NON_LATIN, FALLBACK])?;
    assert!(system.font_id(&font("Pop Translate NonLatin")).is_err());
    let primary = system.font_id(&font(FAMILY))?;
    for text in ["中", "ا", "अ", "😀"] {
        let layout = system.layout_line(
            text,
            px(15.),
            &[FontRun {
                len: text.len(),
                font_id: primary,
            }],
        );
        let glyphs = layout
            .runs
            .iter()
            .flat_map(|run| &run.glyphs)
            .collect::<Vec<_>>();
        assert!(!glyphs.is_empty(), "no shaped glyphs for {text}");
        assert!(
            glyphs.iter().all(|glyph| glyph.id.0 != 0),
            "missing glyph for {text}"
        );
    }
    Ok(())
}
