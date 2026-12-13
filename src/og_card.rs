use crate::frontmatter::OgCardConfig;
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont, VariableFont};
use image::{Rgb, RgbImage};
use std::path::Path;

const WIDTH: u32 = 1200;
const HEIGHT: u32 = 630;
const MARGIN: f32 = 80.0;
const MAX_TITLE_LINES: usize = 4;

/// Renders 1200x630 share images for pages that have no image of their own.
pub struct CardRenderer {
    title_font: FontVec,
    byline_font: FontVec,
    background: Rgb<u8>,
    foreground: Rgb<u8>,
    accent: Rgb<u8>,
}

impl CardRenderer {
    pub fn new(config: &OgCardConfig) -> Result<Self, Box<dyn std::error::Error>> {
        let bytes = std::fs::read(&config.font)
            .map_err(|e| format!("og_card font '{}': {e}", config.font))?;
        let mut title_font = FontVec::try_from_vec(bytes.clone())
            .map_err(|_| format!("og_card font '{}' is not a TrueType/OpenType font", config.font))?;
        let mut byline_font = FontVec::try_from_vec(bytes)
            .map_err(|_| format!("og_card font '{}' is not a TrueType/OpenType font", config.font))?;
        // No-ops for static fonts.
        title_font.set_variation(b"wght", 600.0);
        byline_font.set_variation(b"wght", 400.0);
        Ok(Self {
            title_font,
            byline_font,
            background: parse_hex(&config.background)?,
            foreground: parse_hex(&config.foreground)?,
            accent: parse_hex(&config.accent)?,
        })
    }

    pub fn render(&self, title: &str, byline: &str) -> RgbImage {
        let mut img = RgbImage::from_pixel(WIDTH, HEIGHT, self.background);
        let max_width = WIDTH as f32 - 2.0 * MARGIN;

        let (size, lines) = fit_title(&self.title_font, title, max_width);
        let line_height = size * 1.2;
        let ascent = self.title_font.as_scaled(PxScale::from(size)).ascent();
        let mut baseline = MARGIN + 30.0 + ascent;
        for line in &lines {
            draw_text(&mut img, &self.title_font, size, MARGIN, baseline, line, self.foreground);
            baseline += line_height;
        }

        let rule_y = HEIGHT as f32 - MARGIN - 70.0;
        fill_rect(&mut img, MARGIN as u32, rule_y as u32, 120, 6, self.accent);
        draw_text(&mut img, &self.byline_font, 36.0, MARGIN, HEIGHT as f32 - MARGIN, byline, self.foreground);
        img
    }

    pub fn write(&self, title: &str, byline: &str, dest: &Path) -> Result<(), image::ImageError> {
        self.render(title, byline).save(dest)
    }
}

/// Largest size (stepping down) at which the title wraps into at most MAX_TITLE_LINES.
fn fit_title(font: &FontVec, title: &str, max_width: f32) -> (f32, Vec<String>) {
    let mut size = 84.0;
    loop {
        let lines = wrap(font, size, title, max_width);
        if lines.len() <= MAX_TITLE_LINES || size <= 48.0 {
            return (size, lines);
        }
        size -= 6.0;
    }
}

fn wrap(font: &FontVec, size: f32, text: &str, max_width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
        if !current.is_empty() && text_width(font, size, &candidate) > max_width {
            lines.push(std::mem::replace(&mut current, word.to_string()));
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn text_width(font: &FontVec, size: f32, text: &str) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut width = 0.0;
    let mut prev = None;
    for c in text.chars() {
        let id = scaled.glyph_id(c);
        if let Some(p) = prev {
            width += scaled.kern(p, id);
        }
        width += scaled.h_advance(id);
        prev = Some(id);
    }
    width
}

fn draw_text(img: &mut RgbImage, font: &FontVec, size: f32, x: f32, baseline: f32, text: &str, color: Rgb<u8>) {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut caret = x;
    let mut prev = None;
    for c in text.chars() {
        let id = scaled.glyph_id(c);
        if let Some(p) = prev {
            caret += scaled.kern(p, id);
        }
        let glyph = id.with_scale_and_position(size, point(caret, baseline));
        caret += scaled.h_advance(id);
        prev = Some(id);
        let Some(outlined) = font.outline_glyph(glyph) else { continue };
        let bounds = outlined.px_bounds();
        outlined.draw(|gx, gy, coverage| {
            let px = bounds.min.x as i32 + gx as i32;
            let py = bounds.min.y as i32 + gy as i32;
            if px < 0 || py < 0 || px >= WIDTH as i32 || py >= HEIGHT as i32 {
                return;
            }
            let pixel = img.get_pixel_mut(px as u32, py as u32);
            for i in 0..3 {
                let bg = pixel[i] as f32;
                pixel[i] = (bg + (color[i] as f32 - bg) * coverage.min(1.0)).round() as u8;
            }
        });
    }
}

fn fill_rect(img: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, color: Rgb<u8>) {
    for py in y..(y + h).min(HEIGHT) {
        for px in x..(x + w).min(WIDTH) {
            img.put_pixel(px, py, color);
        }
    }
}

fn parse_hex(s: &str) -> Result<Rgb<u8>, String> {
    let hex = s.trim().trim_start_matches('#');
    let channel = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or(""), 16);
    match (hex.len(), channel(0), channel(2), channel(4)) {
        (6, Ok(r), Ok(g), Ok(b)) => Ok(Rgb([r, g, b])),
        _ => Err(format!("og_card colour '{s}' must be a hex colour like #fffff0")),
    }
}

/// File name for a page's card, derived from its URL: "/writing/my-post/" -> "writing-my-post.png".
pub fn card_filename(page_url: &str) -> String {
    let slug = page_url.trim_matches('/').replace('/', "-");
    format!("{}.png", if slug.is_empty() { "index" } else { &slug })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hex() {
        assert_eq!(parse_hex("#fffff0").unwrap(), Rgb([255, 255, 240]));
        assert_eq!(parse_hex("333333").unwrap(), Rgb([51, 51, 51]));
        assert!(parse_hex("#fff").is_err());
        assert!(parse_hex("#gggggg").is_err());
    }

    #[test]
    fn test_card_filename() {
        assert_eq!(card_filename("/writing/my-post/"), "writing-my-post.png");
        assert_eq!(card_filename("/about/"), "about.png");
        assert_eq!(card_filename("/"), "index.png");
    }
}
