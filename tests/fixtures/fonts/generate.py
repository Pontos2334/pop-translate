"""Regenerate tiny, original test fonts: uv run --no-project --with fonttools generate.py.

These geometric fixtures are MIT-licensed with the repository. They are only
compiled into font regression tests and are never bundled in the application.
"""

from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

ROOT = Path(__file__).parent


def build(filename, family, style, characters, *, bold=False, italic=False):
    glyph_order = [".notdef", *[f"uni{codepoint:04X}" for codepoint in characters]]
    builder = FontBuilder(1000, isTTF=True)
    builder.setupGlyphOrder(glyph_order)
    builder.setupCharacterMap(
        {codepoint: f"uni{codepoint:04X}" for codepoint in characters}
    )
    glyphs = {}
    for name in glyph_order:
        pen = TTGlyphPen(None)
        if name != "uni0020":
            pen.moveTo((50, 0))
            pen.lineTo((450, 0))
            pen.lineTo((450, 700))
            pen.lineTo((50, 700))
            pen.closePath()
        glyphs[name] = pen.glyph()
    builder.setupGlyf(glyphs)
    builder.setupHorizontalMetrics({name: (600, 50) for name in glyph_order})
    builder.setupHorizontalHeader(ascent=800, descent=-200)
    builder.setupNameTable(
        {
            "familyName": family,
            "styleName": style,
            "uniqueFontIdentifier": f"{family}-{style}-1.0",
            "fullName": f"{family} {style}",
            "psName": f"{family.replace(' ', '')}-{style.replace(' ', '')}",
            "version": "Version 1.0",
        }
    )
    builder.setupOS2(
        sTypoAscender=800,
        sTypoDescender=-200,
        usWinAscent=800,
        usWinDescent=200,
        usWeightClass=700 if bold else 400,
        fsSelection=(int(italic) | (int(bold) << 5)) if bold or italic else 64,
    )
    builder.setupPost(italicAngle=-12 if italic else 0)
    builder.setupMaxp()
    builder.font["head"].macStyle = int(bold) | (int(italic) << 1)
    builder.font["head"].created = builder.font["head"].modified = 2082844800
    builder.font.recalcTimestamp = False
    builder.save(ROOT / filename)


latin = [32, 65, 97, 109]
for style, bold, italic in [
    ("Regular", False, False),
    ("Bold", True, False),
    ("Italic", False, True),
    ("Bold Italic", True, True),
]:
    build(
        f"{style.replace(' ', '')}.ttf",
        "Pop Translate Test",
        style,
        latin,
        bold=bold,
        italic=italic,
    )
build("Fallback.ttf", "Pop Translate Fallback", "Regular", [*latin, 0x4E2D])
build("NonLatin.ttf", "Pop Translate NonLatin", "Regular", [0x0627, 0x0905, 0x1F600])
