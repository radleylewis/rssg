use std::{fs, path::Path};

const RASTER_EXTS: &[&str] = &["png", "jpg", "jpeg", "bmp"];

pub fn copy_static_optimized(
    src: &Path,
    dest: &Path,
    max_width: Option<u32>,
    quality: u8,
    converted: &mut Vec<String>,
    prefix: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let Some(name) = path.file_name() else { continue };
        let name_str = name.to_string_lossy();
        let rel = if prefix.is_empty() { name_str.to_string() } else { format!("{prefix}/{name_str}") };
        let dest_base = dest.join(name);
        if path.is_dir() {
            fs::create_dir_all(&dest_base)?;
            copy_static_optimized(&path, &dest_base, max_width, quality, converted, &rel)?;
        } else {
            let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).unwrap_or_default();
            if RASTER_EXTS.contains(&ext.as_str()) {
                let stem = path.file_stem().unwrap_or(name).to_string_lossy();
                let dest_webp = dest.join(format!("{stem}.webp"));
                match encode_webp(&path, &dest_webp, max_width, quality) {
                    Ok(()) => converted.push(rel),
                    Err(e) => {
                        eprintln!("[WARNING] Could not optimize {}: {e} — copying as-is", path.display());
                        fs::copy(&path, &dest_base)?;
                    }
                }
            } else {
                fs::copy(&path, &dest_base)?;
            }
        }
    }
    Ok(())
}

fn encode_webp(src: &Path, dest: &Path, max_width: Option<u32>, quality: u8) -> Result<(), Box<dyn std::error::Error>> {
    let img = image::open(src)?;
    let img = match max_width {
        Some(max_w) if img.width() > max_w => img.resize(max_w, u32::MAX, image::imageops::FilterType::Lanczos3),
        _ => img,
    };
    let data = if img.color().has_alpha() {
        let rgba = img.into_rgba8();
        webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height()).encode(quality as f32)
    } else {
        let rgb = img.into_rgb8();
        webp::Encoder::from_rgb(rgb.as_raw(), rgb.width(), rgb.height()).encode(quality as f32)
    };
    fs::write(dest, &*data)?;
    Ok(())
}

pub fn rewrite_image_refs(html: &str, converted: &[String]) -> String {
    let mut result = html.to_string();
    for rel in converted {
        if let Some((stem, _)) = rel.rsplit_once('.') {
            result = result.replace(
                &format!("/static/{rel}"),
                &format!("/static/{stem}.webp"),
            );
        }
    }
    result
}

/// Adds width/height (read from the built file) and lazy loading to local
/// images in the page body, so the layout doesn't shift as images load.
/// The first image is left eager as it is usually above the fold.
pub fn add_image_attrs(html: &str, dist: &Path) -> String {
    let Some(main_start) = html.find("<main") else { return html.to_string() };
    let (head, body) = html.split_at(main_start);
    let mut out = String::with_capacity(html.len() + 256);
    out.push_str(head);
    let mut rest = body;
    let mut first = true;
    while let Some(pos) = rest.find("<img") {
        out.push_str(&rest[..pos]);
        let Some(end) = rest[pos..].find('>') else { break };
        let tag = &rest[pos..pos + end + 1];
        out.push_str(&with_image_attrs(tag, dist, first));
        first = false;
        rest = &rest[pos + end + 1..];
    }
    out.push_str(rest);
    out
}

fn with_image_attrs(tag: &str, dist: &Path, first: bool) -> String {
    let mut extra = String::new();
    if !tag.contains(" width=") && !tag.contains(" height=") {
        let src = attr_value(tag, "src").unwrap_or_default();
        if let Some(rel) = src.strip_prefix('/').filter(|_| !src.starts_with("//")) {
            let rel = rel.split(['?', '#']).next().unwrap_or(rel);
            if let Ok((w, h)) = image::image_dimensions(dist.join(rel)) {
                extra.push_str(&format!(" width=\"{w}\" height=\"{h}\""));
            }
        }
    }
    if !first && !tag.contains(" loading=") {
        extra.push_str(" loading=\"lazy\"");
    }
    if extra.is_empty() {
        return tag.to_string();
    }
    let close = if tag.ends_with("/>") { tag.len() - 2 } else { tag.len() - 1 };
    let (start, end) = tag.split_at(close);
    format!("{}{extra} {}", start.trim_end(), end)
}

fn attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    for quote in ['"', '\''] {
        let key = format!(" {name}={quote}");
        if let Some(i) = tag.find(&key) {
            let v = &tag[i + key.len()..];
            return v.find(quote).map(|j| &v[..j]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    mod tempdir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new(name: &str) -> Self {
                let p = std::env::temp_dir().join(format!("rssg-img-test-{}-{name}", std::process::id()));
                std::fs::create_dir_all(p.join("static")).unwrap();
                image::RgbImage::new(40, 30).save(p.join("static/a.png")).unwrap();
                Dir(p)
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
    }

    #[test]
    fn test_add_image_attrs_dimensions_and_lazy() {
        let d = tempdir::Dir::new("lazy");
        let html = r#"<header><img src="/static/a.png" /></header><main><img alt="x" src="/static/a.png" /><p>t</p><img src="/static/a.png"></main>"#;
        let out = add_image_attrs(html, &d.0);
        assert!(out.starts_with(r#"<header><img src="/static/a.png" /></header>"#));
        assert!(out.contains(r#"<img alt="x" src="/static/a.png" width="40" height="30" />"#));
        assert!(out.contains(r#"<img src="/static/a.png" width="40" height="30" loading="lazy" >"#));
    }

    #[test]
    fn test_add_image_attrs_leaves_existing_and_remote() {
        let d = tempdir::Dir::new("existing");
        let html = r#"<main><img src="https://x.com/a.png" /><img src="/static/a.png" width="5" loading="eager" /><img src="/static/missing.png" /></main>"#;
        let out = add_image_attrs(html, &d.0);
        assert!(out.contains(r#"<img src="https://x.com/a.png" />"#));
        assert!(out.contains(r#"<img src="/static/a.png" width="5" loading="eager" />"#));
        assert!(out.contains(r#"<img src="/static/missing.png" loading="lazy" />"#));
    }
}
