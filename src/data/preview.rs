//! ボードに貼ったリンクの、題名と絵。

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;

use super::http;
use crate::domain::youtube_id;

/// 題名と絵は、ページの初めのほうに書いてある。
const HEAD: u64 = 1024 * 1024;

#[derive(Debug, Default)]
pub struct Preview {
    pub title: Option<String>,
    pub picture: Option<Vec<u8>>,
}

/// 終わるまで止まるので、画面のスレッドでは呼ばない。
pub fn preview(url: &str) -> Result<Preview> {
    if let Some(id) = youtube_id(url) {
        return youtube(id);
    }
    let reply = http::get(url, &[])?;
    if reply.kind().starts_with("image/") {
        return Ok(Preview {
            title: None,
            picture: Some(reply.image()?),
        });
    }
    ensure!(
        reply.status == 200,
        "ページを読めません（{}）",
        reply.status
    );
    // 途中で切れていてもよいが、文字コードが違うものを読むと、題名が化ける。
    let page = String::from_utf8_lossy(&reply.start(HEAD)?).into_owned();
    let meta = |names: &[&str]| names.iter().find_map(|name| meta(&page, name));
    let title = meta(&["og:title", "twitter:title"]).or_else(|| title(&page));
    let picture = meta(&["og:image", "og:image:url", "twitter:image"]);
    Ok(Preview {
        title: title.filter(|title| !title.is_empty() && !title.contains('\u{fffd}')),
        picture: picture.and_then(|picture| http::image(&absolute(&picture, url)?).ok()),
    })
}

fn youtube(id: &str) -> Result<Preview> {
    let video = http::encode(&format!("https://www.youtube.com/watch?v={id}"));
    let about = http::get(
        &format!("https://www.youtube.com/oembed?format=json&url={video}"),
        &[],
    )?;
    ensure!(
        about.status == 200,
        "動画が見つかりません（{}）",
        about.status
    );
    let about: Value = about.json()?;
    let title = about.get("title").and_then(Value::as_str);
    // 大きい絵は、ない動画もある。2つ目は、上下に黒い帯の入らない大きさ。
    let picture = ["maxresdefault", "mqdefault"]
        .iter()
        .find_map(|size| http::image(&format!("https://i.ytimg.com/vi/{id}/{size}.jpg")).ok());
    Ok(Preview {
        title: Some(title.context("動画の題名がありません")?.to_owned()),
        picture,
    })
}

/// `<meta property="og:title" content="…">` の中身。
fn meta(page: &str, name: &str) -> Option<String> {
    let tags = page.split("<meta").skip(1);
    let mut tags = tags.filter_map(|rest| Some(rest.split_once('>')?.0));
    tags.find_map(|tag| {
        let named = |key| attribute(tag, key).is_some_and(|value| value == name);
        (named("property") || named("name"))
            .then(|| attribute(tag, "content"))
            .flatten()
            .map(unescape)
            .filter(|value| !value.is_empty())
    })
}

fn title(page: &str) -> Option<String> {
    let (_, rest) = page.split_once("<title")?;
    let (_, rest) = rest.split_once('>')?;
    Some(unescape(rest.split_once("</title")?.0))
}

/// 属性の値。引用符で囲んであるものだけを読む。
fn attribute<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = tag;
    loop {
        let (before, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| ['"', '\''].contains(c));
        let Some(quote) = quote else {
            rest = after;
            continue;
        };
        let (value, next) = after[1..].split_once(quote)?;
        let found = before.split_whitespace().next_back()?;
        if found.eq_ignore_ascii_case(key) {
            return Some(value);
        }
        rest = next;
    }
}

/// 「&amp;」のような書き方を戻し、改行や続いた空白を1つにする。
fn unescape(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        plain.push_str(before);
        let end = after.find(';').filter(|&end| end <= 8);
        let found = end.and_then(|end| Some((symbol(&after[..end])?, &after[end + 1..])));
        rest = match found {
            Some((c, next)) => {
                plain.push(c);
                next
            }
            None => {
                plain.push('&');
                after
            }
        };
    }
    plain.push_str(rest);
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn symbol(name: &str) -> Option<char> {
    let number = |digits: &str, radix| char::from_u32(u32::from_str_radix(digits, radix).ok()?);
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        _ => match name.strip_prefix('#')? {
            hex if hex.starts_with(['x', 'X']) => number(&hex[1..], 16),
            digits => number(digits, 10),
        },
    }
}

/// ページに書いてある場所を、そのまま開けるURLにする。
fn absolute(address: &str, page: &str) -> Option<String> {
    if let Some(rest) = address.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    if let Some(rest) = address.strip_prefix("http://") {
        return Some(format!("https://{rest}"));
    }
    if address.starts_with("https://") {
        return Some(address.to_owned());
    }
    let (_, rest) = page.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let path = address.strip_prefix('/')?;
    Some(format!("https://{host}/{path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_pictures_are_read_from_a_page() {
        let page = r#"<html><head><title lang="ja">
            地図 &amp; 宝箱&#65281; &x </title>
            <meta charset=utf-8><meta content='A "B"' property='og:title'/>
            <META name=viewport content="x">
            <meta name="twitter:image" content="/a.png?x=1&amp;y=2"></head>"#;
        assert_eq!(title(page).unwrap(), "地図 & 宝箱！ &x");
        assert_eq!(meta(page, "og:title").unwrap(), "A \"B\"");
        assert_eq!(meta(page, "og:image"), None);
        let picture = meta(page, "twitter:image").unwrap();
        let from = "https://example.com/x/y?z";
        assert_eq!(
            absolute(&picture, from).unwrap(),
            "https://example.com/a.png?x=1&y=2"
        );
        assert_eq!(
            absolute("//cdn.example.com/b", from).unwrap(),
            "https://cdn.example.com/b"
        );
        for broken in ["", "<title", "<meta", "<meta content=\"", "<title>a"] {
            assert_eq!(title(broken), None);
            assert_eq!(meta(broken, "og:title"), None);
        }
    }

    /// 本物のページが、今も読めるか。`cargo test -- --ignored` のときだけ通信する。
    #[test]
    #[ignore = "通信する"]
    fn real_pages_can_be_read() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.nicovideo.jp/watch/sm9",
            "https://store.steampowered.com/app/620/Portal_2/",
        ] {
            let found = preview(url).unwrap();
            println!("{url}: {:?}", found.title);
            assert!(found.title.is_some(), "{url}");
            let picture = found.picture.unwrap_or_else(|| panic!("{url} に絵がない"));
            image::load_from_memory(&picture).unwrap();
        }
    }
}
