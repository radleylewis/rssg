use std::{fs, io, path::Path};

/// Internal `href`/`src` targets in the built site that don't resolve to a file in `dist`.
/// Returns (page, link) pairs, sorted.
pub fn find_broken_links(dist: &Path, base_url: &str) -> io::Result<Vec<(String, String)>> {
    let base = base_url.trim().trim_end_matches('/');
    let mut html_files = Vec::new();
    collect_html(dist, &mut html_files)?;

    let mut broken = Vec::new();
    for file in html_files {
        let html = fs::read_to_string(&file)?;
        let page = format!("/{}", file.strip_prefix(dist).unwrap_or(&file).to_string_lossy());
        for link in internal_links(&html, base) {
            if !resolves(dist, &link) {
                broken.push((page.clone(), link));
            }
        }
    }
    broken.sort();
    broken.dedup();
    Ok(broken)
}

fn collect_html(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_html(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "html") {
            out.push(path);
        }
    }
    Ok(())
}

/// Site-relative paths ("/writing/foo/") from href and src attributes, with query and fragment removed.
fn internal_links(html: &str, base: &str) -> Vec<String> {
    let mut links = Vec::new();
    for attr in [" href=", " src="] {
        let mut rest = html;
        while let Some(pos) = rest.find(attr) {
            rest = &rest[pos + attr.len()..];
            let Some(quote) = rest.chars().next().filter(|&c| c == '"' || c == '\'') else { continue };
            let Some(end) = rest[1..].find(quote) else { break };
            let value = &rest[1..1 + end];
            rest = &rest[1 + end..];

            let path = if !base.is_empty() && value.starts_with(base) {
                &value[base.len()..]
            } else {
                value
            };
            let path = if path.is_empty() { "/" } else { path };
            if !path.starts_with('/') || path.starts_with("//") {
                continue;
            }
            let path = path.split(['?', '#']).next().unwrap_or(path);
            links.push(path.to_string());
        }
    }
    links
}

fn resolves(dist: &Path, link: &str) -> bool {
    let target = dist.join(link.trim_start_matches('/'));
    if link.ends_with('/') {
        target.join("index.html").is_file()
    } else {
        target.is_file() || target.join("index.html").is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_internal_links_extracts_and_normalises() {
        let html = r##"<a href="/writing/">w</a><img src="/static/a.webp?v=1" />
            <a href='https://example.com/about/#me'>a</a><a href="https://other.com/x">x</a>
            <a href="//cdn.com/y">y</a><a href="#top">t</a><a href="mailto:a@b.c">m</a>"##;
        assert_eq!(
            internal_links(html, "https://example.com"),
            vec!["/writing/", "/about/", "/static/a.webp"]
        );
    }

    #[test]
    fn test_find_broken_links() {
        let dist = std::env::temp_dir().join(format!("rssg_links_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dist);
        fs::create_dir_all(dist.join("writing/post")).unwrap();
        fs::create_dir_all(dist.join("static")).unwrap();
        fs::write(dist.join("static/a.webp"), b"").unwrap();
        fs::write(dist.join("writing/post/index.html"), "").unwrap();
        fs::write(
            dist.join("index.html"),
            r#"<a href="/writing/post/">ok</a><a href="/writing/post">ok</a><img src="/static/a.webp" />
               <a href="/writing/gone/">bad</a><img src="/static/missing.png" />"#,
        )
        .unwrap();
        let broken = find_broken_links(&dist, "https://example.com").unwrap();
        fs::remove_dir_all(&dist).unwrap();
        assert_eq!(
            broken,
            vec![
                ("/index.html".to_string(), "/static/missing.png".to_string()),
                ("/index.html".to_string(), "/writing/gone/".to_string()),
            ]
        );
    }
}
