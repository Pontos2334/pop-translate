//! Headless tests for CPUI font resolution, fallback, and multi-script shaping.
#![cfg(feature = "ui-tests")]

use anyhow::Result;
use cpui::{Font, FontSet, FontSpec, FontSystem, TextDirection};

const REGULAR: &[u8] = include_bytes!("fixtures/fonts/Regular.ttf");
const BOLD: &[u8] = include_bytes!("fixtures/fonts/Bold.ttf");
const ITALIC: &[u8] = include_bytes!("fixtures/fonts/Italic.ttf");
const BOLD_ITALIC: &[u8] = include_bytes!("fixtures/fonts/BoldItalic.ttf");
const FALLBACK: &[u8] = include_bytes!("fixtures/fonts/Fallback.ttf");
const NON_LATIN: &[u8] = include_bytes!("fixtures/fonts/NonLatin.ttf");

fn font_system(ui_specs: Vec<FontSpec>) -> Result<FontSystem> {
    let mut fonts = FontSet::default();
    fonts.ui = ui_specs;
    fonts.cjk_language = Some("zh-CN".into());
    FontSystem::new(&fonts).map_err(|e| anyhow::anyhow!("{e}"))
}

#[test]
fn configured_weights_and_styles_shape_and_measure() -> Result<()> {
    let system = font_system(vec![
        FontSpec::Bytes(REGULAR),
        FontSpec::Bytes(BOLD),
        FontSpec::Bytes(ITALIC),
        FontSpec::Bytes(BOLD_ITALIC),
    ])?;

    for face in [
        Font::ui(15.0),
        Font::ui(15.0).bold(),
        Font::ui(15.0).italic(),
        Font::ui(15.0).bold().italic(),
    ] {
        let metrics = system.metrics(face);
        assert!(metrics.ascent + metrics.descent > 0.0);
        let width = system.measure(face, "mm");
        assert!(width > system.measure(face, "m"));
    }
    Ok(())
}

#[test]
fn explicit_fallbacks_ignore_missing_names_and_shape_mixed_scripts() -> Result<()> {
    let system = font_system(vec![
        FontSpec::Name("Missing Test Font".into()),
        FontSpec::Bytes(REGULAR),
        FontSpec::Bytes(FALLBACK),
        FontSpec::Bytes(NON_LATIN),
    ])?;

    let text = "A中";
    let mut clusters = Vec::new();
    system.clusters(Font::ui(15.0), text, TextDirection::Ltr, |cluster| {
        clusters.push(cluster);
    });
    assert_eq!(clusters.len(), 2);
    assert!(clusters.iter().all(|c| c.width > 0.0));
    Ok(())
}

#[test]
fn unicode_fallback_shapes_cjk_arabic_devanagari_and_emoji() -> Result<()> {
    let system = font_system(vec![
        FontSpec::Bytes(REGULAR),
        FontSpec::Bytes(NON_LATIN),
        FontSpec::Bytes(FALLBACK),
    ])?;

    for text in ["中", "ا", "अ", "😀"] {
        let mut clusters = Vec::new();
        system.clusters(Font::ui(15.0), text, TextDirection::Ltr, |cluster| {
            clusters.push(cluster);
        });
        assert!(!clusters.is_empty(), "no shaped clusters for {text}");
        assert!(
            clusters.iter().all(|c| c.width > 0.0),
            "zero-width cluster for {text}: {clusters:?}"
        );
    }
    Ok(())
}
