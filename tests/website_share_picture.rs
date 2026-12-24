//! Chats and social networks load the share picture of the web editor from the
//! address where the site is published.
use std::path::Path;

const SITE: &str = "https://scbrown.github.io/pixelsrc/";

/// The `content` of the `<meta>` element whose `property` or `name` is `key`.
fn meta(html: &str, key: &str) -> String {
    let line = html
        .lines()
        .find(|line| line.contains("<meta") && line.contains(&format!("=\"{key}\"")))
        .unwrap_or_else(|| panic!("no {key}"));
    line.split("content=\"").nth(1).unwrap().split('"').next().unwrap().to_string()
}

#[test]
fn the_share_picture_is_a_file_of_the_published_site() {
    let website = Path::new(env!("CARGO_MANIFEST_DIR")).join("website");
    let html = std::fs::read_to_string(website.join("index.html")).unwrap();
    assert_eq!(meta(&html, "og:url"), SITE);
    for key in ["og:image", "twitter:image"] {
        let address = meta(&html, key);
        let file = address.strip_prefix(SITE).unwrap_or_else(|| panic!("{key}: {address}"));
        // The build copies `public/` as it is. It neither copies other files nor
        // rewrites the addresses in these elements.
        let picture = image::open(website.join("public").join(file))
            .unwrap_or_else(|e| panic!("{key}: {file} is not published: {e}"));
        assert_eq!((picture.width(), picture.height()), (1280, 640));
    }
}
