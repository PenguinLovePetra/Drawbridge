//! ゲームやアニメに1枚ずつあるボード。写真、リンク、メモをピンで留め、紐で結ぶ。

use std::path::PathBuf;

/// ピンの場所。ボードには端がなく、貼り始めた所が (0, 0) になる。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
}

impl Spot {
    pub fn new(x: f32, y: f32) -> Spot {
        Spot { x, y }
    }

    pub fn shifted(self, x: f32, y: f32) -> Spot {
        Spot::new(self.x + x, self.y + y)
    }
}

/// ボードのために保存した画像。
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// 元のままの画像。
    pub file: PathBuf,
    /// ボードに出すための、小さくした画像。
    pub small: PathBuf,
    /// 幅を1としたときの高さ。
    pub ratio: f32,
}

/// メモの紙の色。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Paper {
    #[default]
    Yellow,
    Pink,
    Blue,
    Green,
}

impl Paper {
    pub const ALL: [Paper; 4] = [Paper::Yellow, Paper::Pink, Paper::Blue, Paper::Green];

    pub fn label(self) -> &'static str {
        match self {
            Paper::Yellow => "黄色",
            Paper::Pink => "ピンク",
            Paper::Blue => "水色",
            Paper::Green => "緑",
        }
    }

    /// DBに保存する値。
    pub fn key(self) -> &'static str {
        match self {
            Paper::Yellow => "yellow",
            Paper::Pink => "pink",
            Paper::Blue => "blue",
            Paper::Green => "green",
        }
    }

    pub fn from_key(key: &str) -> Paper {
        let found = Paper::ALL.into_iter().find(|paper| paper.key() == key);
        found.unwrap_or_default()
    }
}

/// ピンで留めるもの。
#[derive(Clone, Debug, PartialEq)]
pub enum Scrap {
    Photo {
        picture: Picture,
        caption: String,
    },
    Link {
        url: String,
        title: String,
        picture: Option<Picture>,
    },
    Note {
        text: String,
        paper: Paper,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pinned {
    pub id: i64,
    pub spot: Spot,
    pub scrap: Scrap,
}

/// 2つのピンを結ぶ紐。向きはないので、いつも小さいidを先にする。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Yarn {
    pub from: i64,
    pub to: i64,
}

impl Yarn {
    /// 同じもの同士は結べない。
    pub fn new(a: i64, b: i64) -> Option<Yarn> {
        (a != b).then(|| Yarn {
            from: a.min(b),
            to: a.max(b),
        })
    }

    pub fn holds(self, id: i64) -> bool {
        self.from == id || self.to == id
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    /// 奥にあるものから順に並ぶ。
    pub items: Vec<Pinned>,
    pub yarns: Vec<Yarn>,
}

impl Board {
    pub fn item(&self, id: i64) -> Option<&Pinned> {
        self.items.iter().find(|item| item.id == id)
    }

    /// `near` の近くで、ほかのピンと重ならない場所。
    pub fn free_spot(&self, near: Spot) -> Spot {
        const APART: f32 = 34.;
        let taken = |spot: Spot| {
            let mut pins = self.items.iter().map(|item| item.spot);
            pins.any(|pin| (pin.x - spot.x).hypot(pin.y - spot.y) < APART * 0.8)
        };
        let mut spot = near;
        while taken(spot) {
            spot = spot.shifted(APART, APART);
        }
        spot
    }
}

/// まとめて貼るときの、`ix` 番目の場所。重ならないように、横に並べて折り返す。
pub fn spread(near: Spot, ix: usize, count: usize) -> Spot {
    const COLUMNS: usize = 4;
    const STEP: (f32, f32) = (270., 250.);
    let columns = count.clamp(1, COLUMNS);
    let first = (columns - 1) as f32 / 2.;
    near.shifted(
        ((ix % columns) as f32 - first) * STEP.0,
        (ix / columns) as f32 * STEP.1,
    )
}

/// 貼り付けた文字が、リンクになるときのURL。
pub fn link_in(text: &str) -> Option<String> {
    let text = text.trim();
    let bare = ["www.", "youtube.com/", "youtu.be/"];
    let url = match text {
        _ if text.contains(char::is_whitespace) => return None,
        _ if bare.iter().any(|start| text.starts_with(start)) => format!("https://{text}"),
        _ => text.to_owned(),
    };
    let address = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = address.split(['/', '?', '#']).next()?;
    (host.contains('.') && !host.starts_with('.') && !host.ends_with('.')).then_some(url)
}

/// どこのページかを表す、短い名前。
pub fn site_of(url: &str) -> &str {
    let address = url.split_once("://").map_or(url, |(_, address)| address);
    let host = address.split(['/', '?', '#']).next().unwrap_or(address);
    host.strip_prefix("www.").unwrap_or(host)
}

/// YouTubeの動画なら、その番号。
pub fn youtube_id(url: &str) -> Option<&str> {
    let (_, address) = url.split_once("://")?;
    let (host, path) = address.split_once('/')?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let host = host.strip_prefix("m.").unwrap_or(host);
    let id = match host {
        "youtu.be" => path,
        "youtube.com" | "music.youtube.com" => match path.split_once('?') {
            Some(("watch", query)) => {
                let mut parts = query.split('&');
                parts.find_map(|part| part.strip_prefix("v="))?
            }
            _ => ["shorts/", "live/", "embed/"]
                .iter()
                .find_map(|kind| path.strip_prefix(kind))?,
        },
        _ => return None,
    };
    let id = id.split(['?', '&', '#', '/']).next()?;
    let valid = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    (id.len() == 11 && id.chars().all(valid)).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_address_becomes_a_link() {
        for (text, url) in [
            (" https://example.com/a?b#c \n", "https://example.com/a?b#c"),
            ("http://example.com", "http://example.com"),
            ("www.example.com/x", "https://www.example.com/x"),
            ("youtu.be/abc", "https://youtu.be/abc"),
        ] {
            assert_eq!(link_in(text).as_deref(), Some(url));
        }
        for text in [
            "",
            "ボスは https://example.com を見る",
            "https://",
            "a.b",
            "file:///C:/a",
        ] {
            assert_eq!(link_in(text), None, "{text}");
        }
        assert_eq!(
            site_of("https://www.nicovideo.jp/watch/sm9"),
            "nicovideo.jp"
        );
    }

    #[test]
    fn youtube_videos_are_recognized_in_every_form() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s",
            "https://www.youtube.com/watch?list=PL1&v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=x",
            "https://m.youtube.com/shorts/dQw4w9WgXcQ",
            "https://youtube.com/live/dQw4w9WgXcQ#a",
        ] {
            assert_eq!(youtube_id(url), Some("dQw4w9WgXcQ"), "{url}");
        }
        for url in [
            "https://www.youtube.com/@channel",
            "https://www.youtube.com/watch?v=../../x",
            "https://example.com/watch?v=dQw4w9WgXcQ",
        ] {
            assert_eq!(youtube_id(url), None, "{url}");
        }
    }

    #[test]
    fn new_things_do_not_hide_the_old_ones() {
        let note = |id, spot| Pinned {
            id,
            spot,
            scrap: Scrap::Note {
                text: String::new(),
                paper: Paper::Yellow,
            },
        };
        let mut board = Board::default();
        for id in 0..5 {
            let spot = board.free_spot(Spot::default());
            assert!(board.items.iter().all(|item| item.spot != spot));
            board.items.push(note(id, spot));
        }
        let spots: Vec<Spot> = (0..6).map(|ix| spread(Spot::default(), ix, 6)).collect();
        assert_eq!(spots[0].x, -spots[3].x, "中央に揃える");
        assert!(spots[4].y > spots[3].y && spots[4].x == spots[0].x);
        assert_eq!(spread(Spot::new(5., 6.), 0, 1), Spot::new(5., 6.));
    }
}
