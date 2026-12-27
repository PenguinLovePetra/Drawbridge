//! ボードに貼る紙。写真、リンクのカード、メモ。
//!
//! GPUIは、文字や画像を傾けて描けない。1枚をSVGで組み立て、裏で絵にしてから貼る。

use std::collections::HashMap;
use std::f32::consts::SQRT_2;
use std::fmt::Write as _;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AppContext as _, Context, DevicePixels, RenderImage, SvgRenderer, SvgSize, Task, size};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};

use super::camera::Extent;
use crate::domain::{Paper, Picture, Pinned, Scrap, Spot, site_of, youtube_id};
use crate::ui::theme::BoardLook;

/// 紙の上の端から、ピンまで。
const PIN_INSET: f32 = 11.;
/// 傾きの大きさ（度）。
const LEAN: f32 = 3.2;
/// 手で書いたように見えるフォント。なければ、本文と同じものになる。
const HAND: &str = "'UD Digi Kyokasho NK','UD デジタル 教科書体 NK','Yu Gothic UI','Meiryo'";
const PRINT: &str = "'Noto Sans JP','Yu Gothic UI','Meiryo'";
const INK: &str = "#33302b";
/// 札の文字と帯の色。
const PANEL_INK: &str = "#141618";
/// 札の上の帯の太さ。
const BAND: f32 = 22.;

/// 紙の上に、決まった大きさで並べたもの。ピンの場所には関係しない。
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub width: f32,
    pub height: f32,
    /// 度。
    lean: f32,
    face: Face,
    pub look: BoardLook,
}

#[derive(Clone, Debug, PartialEq)]
enum Face {
    Photo {
        picture: PathBuf,
        height: f32,
        caption: Vec<String>,
    },
    Link {
        picture: Option<(PathBuf, f32)>,
        title: Vec<String>,
        site: String,
        video: bool,
    },
    Note {
        text: Vec<String>,
        paper: Paper,
    },
}

const PHOTO: (f32, f32) = (230., 11.);
const CAPTION: (f32, f32) = (15., 20.);
const LINK: (f32, f32) = (236., 10.);
const LINK_TOP: f32 = 24.;
const TITLE: (f32, f32) = (14., 19.);
const NOTE: (f32, f32) = (180., 15.);
const NOTE_TOP: f32 = 30.;
const WRITING: (f32, f32) = (16., 22.);
/// めくれた角の、下の辺と右の辺での長さ。
const FOLD: (f32, f32) = (34., 25.);

impl Sheet {
    pub fn of(item: &Pinned, look: BoardLook) -> Sheet {
        let (width, height, face) = match &item.scrap {
            Scrap::Photo { picture, caption } => {
                let (width, inset) = PHOTO;
                let inner = width - inset * 2.;
                let picture_height = (inner * picture.ratio).clamp(100., 290.).round();
                let caption = wrap(caption, inner / CAPTION.0, 2);
                let foot = match caption.len() {
                    0 => 28.,
                    lines => 14. + lines as f32 * CAPTION.1,
                };
                let face = Face::Photo {
                    picture: picture.small.clone(),
                    height: picture_height,
                    caption,
                };
                let top = photo_top(look);
                (width, top + picture_height + foot, face)
            }
            Scrap::Link {
                url,
                title,
                picture,
            } => {
                let (width, inset) = LINK;
                let inner = width - inset * 2.;
                let height_of =
                    |picture: &Picture| (inner * picture.ratio).clamp(90., 170.).round();
                let picture = picture.as_ref();
                let picture = picture.map(|picture| (picture.small.clone(), height_of(picture)));
                let title = wrap(title, (inner - 4.) / TITLE.0, 3);
                let shown = picture.as_ref().map_or(0., |(_, height)| height + 8.);
                let height = link_top(look) + shown + title.len() as f32 * TITLE.1 + 30.;
                let face = Face::Link {
                    picture,
                    site: site_of(url).to_owned(),
                    video: youtube_id(url).is_some(),
                    title,
                };
                (width, height, face)
            }
            Scrap::Note { text, paper } => {
                let (width, inset) = NOTE;
                let text = wrap(text, (width - inset * 2.) / WRITING.0, 12);
                // めくれた角に、文字がかからないようにする。
                let foot = if look == BoardLook::Paper { 28. } else { 18. };
                let height = (note_top(look) + text.len() as f32 * WRITING.1 + foot).max(150.);
                (
                    width,
                    height,
                    Face::Note {
                        text,
                        paper: *paper,
                    },
                )
            }
        };
        Sheet {
            width,
            height,
            lean: match look {
                BoardLook::Paper => lean(item.id),
                BoardLook::Panel | BoardLook::Glass => 0.,
            },
            face,
            look,
        }
    }

    /// ピンを (0, 0) としたときの、傾ける前の紙。
    pub fn extent(&self) -> Extent {
        let half = self.width / 2.;
        Extent {
            min: Spot::new(-half, -PIN_INSET),
            max: Spot::new(half, self.height - PIN_INSET),
        }
    }

    /// 角の丸み。
    pub fn radius(&self) -> f32 {
        match self.look {
            BoardLook::Paper => 1.5,
            BoardLook::Panel => 4.,
            BoardLook::Glass => 16.,
        }
    }

    /// 傾けた紙がすべて入る絵の、大きさとピンの場所。
    pub fn canvas(&self) -> Canvas {
        let (sin, cos) = self.lean.to_radians().sin_cos();
        let Extent { min, max } = self.extent();
        let corners = [
            (min.x, min.y),
            (max.x, min.y),
            (min.x, max.y),
            (max.x, max.y),
        ]
        .map(|(x, y)| (x * cos - y * sin, x * sin + y * cos));
        let reach = |pick: fn(&(f32, f32)) -> f32| {
            let values = corners.iter().map(pick);
            let low = values.clone().fold(f32::MAX, f32::min);
            let high = values.fold(f32::MIN, f32::max);
            ((-low).ceil() + 2., high.ceil() + 2.)
        };
        let ((left, right), (above, below)) = (reach(|c| c.0), reach(|c| c.1));
        Canvas {
            width: left + right,
            height: above + below,
            pin: (left, above),
        }
    }

    fn picture(&self) -> Option<(&Path, f32, f32)> {
        match &self.face {
            Face::Photo {
                picture, height, ..
            } => Some((picture, PHOTO.0 - PHOTO.1 * 2., *height)),
            Face::Link {
                picture: Some((picture, height)),
                ..
            } => Some((picture, LINK.0 - LINK.1 * 2., *height)),
            _ => None,
        }
    }

    /// `picture` は、もう埋め込める形にした画像。
    fn svg(&self, picture: Option<&str>) -> String {
        let Canvas { width, height, pin } = self.canvas();
        let (paper_width, paper_height) = (self.width, self.height);
        let mut svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' \
             width='{width}' height='{height}' viewBox='0 0 {width} {height}'>\
             <defs>\
             <linearGradient id='paper' x1='0' y1='0' x2='0' y2='1'>\
             <stop offset='0' stop-color='#fff' stop-opacity='.35'/>\
             <stop offset='.35' stop-color='#fff' stop-opacity='0'/>\
             <stop offset='1' stop-color='#000' stop-opacity='.07'/></linearGradient>\
             <linearGradient id='gloss' x1='0' y1='0' x2='1' y2='1'>\
             <stop offset='0' stop-color='#fff' stop-opacity='.22'/>\
             <stop offset='.42' stop-color='#fff' stop-opacity='.04'/>\
             <stop offset='.43' stop-color='#fff' stop-opacity='0'/></linearGradient>\
             </defs>\
             <g transform='translate({} {}) rotate({}) translate({} {})'>",
            pin.0,
            pin.1,
            self.lean,
            -paper_width / 2.,
            -PIN_INSET,
        );
        let fill = match &self.face {
            Face::Photo { .. } => "#fcfbf7",
            Face::Link { .. } => "#f3f0e6",
            Face::Note { paper, .. } => paper_color(*paper),
        };
        let radius = self.radius();
        let folded = self.look == BoardLook::Paper && matches!(self.face, Face::Note { .. });
        let sheet = |fill: &str| match folded {
            // めくれた分だけ、紙の角がない。
            true => format!(
                "<path d='M0 0H{paper_width}V{}L{} {paper_height}H0Z' fill='{fill}'/>",
                paper_height - FOLD.1,
                paper_width - FOLD.0,
            ),
            false => format!(
                "<rect width='{paper_width}' height='{paper_height}' rx='{radius}' fill='{fill}'/>"
            ),
        };
        match self.look {
            // 白い札。上の帯に、何の札かを書く。
            BoardLook::Panel => {
                let (band, ink, name) = match &self.face {
                    Face::Photo { .. } => (PANEL_INK, "#fff", "IMAGE"),
                    Face::Link { video: true, .. } => (PANEL_INK, "#fff", "VIDEO"),
                    Face::Link { .. } => (PANEL_INK, "#fff", "LINK"),
                    Face::Note { .. } => (fill, PANEL_INK, "MEMO"),
                };
                let _ = write!(
                    svg,
                    "{}<path d='M0 {BAND}V{radius}Q0 0 {radius} 0H{}Q{paper_width} 0 {paper_width} \
                     {radius}V{BAND}Z' fill='{band}'/>\
                     <rect x='10' y='8' width='3' height='7' fill='{ink}'/>\
                     <text x='18' y='15' font-size='10' letter-spacing='1.2' font-weight='700' \
                     font-family=\"Bahnschrift,{PRINT}\" fill='{ink}'>{name}</text>",
                    sheet("#f6f7f7"),
                    paper_width - radius,
                );
            }
            // ガラスは後ろに描いてあるので、色だけを薄く重ねる。
            BoardLook::Glass => {
                if let Face::Note { paper, .. } = &self.face {
                    // 紙の淡い色を透かすと濁るので、濃い色ガラスにする。
                    let tint = match paper {
                        Paper::Yellow => "#c27a00",
                        Paper::Pink => "#d6246e",
                        Paper::Blue => "#0f86e0",
                        Paper::Green => "#0b9a63",
                    };
                    let _ = write!(svg, "<g opacity='.58'>{}</g>", sheet(tint));
                }
            }
            BoardLook::Paper => {
                svg += &sheet(fill);
                svg += &sheet("url(#paper)");
            }
        }
        match &self.face {
            Face::Photo {
                height, caption, ..
            } => {
                let inset = PHOTO.1;
                let top = photo_top(self.look);
                self.push_picture(&mut svg, picture, (inset, top), *height);
                let first = top + height + CAPTION.1 - 1.;
                for (ix, line) in caption.iter().enumerate() {
                    let at = (paper_width / 2., first + ix as f32 * CAPTION.1);
                    push_text(&mut svg, line, at, CAPTION.0, Pen::Caption, self.look);
                }
            }
            Face::Link {
                picture: shown,
                title,
                site,
                video,
            } => {
                let inset = LINK.1;
                let mut top = link_top(self.look);
                if let Some((_, height)) = shown {
                    self.push_picture(&mut svg, picture, (inset, top), *height);
                    if *video {
                        push_play(&mut svg, (paper_width / 2., top + height / 2.));
                    }
                    top += height + 8.;
                }
                for (ix, line) in title.iter().enumerate() {
                    let at = (inset + 2., top + ix as f32 * TITLE.1 + 13.);
                    push_text(&mut svg, line, at, TITLE.0, Pen::Title, self.look);
                }
                let foot = top + title.len() as f32 * TITLE.1 + 14.;
                let at = (inset + 2., foot);
                push_text(&mut svg, site, at, 11., Pen::Site, self.look);
            }
            Face::Note { text, .. } => {
                for (ix, line) in text.iter().enumerate() {
                    let at = (NOTE.1, note_top(self.look) + ix as f32 * WRITING.1 + 15.);
                    push_text(&mut svg, line, at, WRITING.0, Pen::Hand, self.look);
                }
                if folded {
                    push_fold(&mut svg, (paper_width, paper_height), fill);
                }
            }
        }
        svg += "</g></svg>";
        svg
    }

    fn push_picture(&self, svg: &mut String, picture: Option<&str>, at: (f32, f32), height: f32) {
        let (x, y) = at;
        let width = self.width - x * 2.;
        let place = format!("x='{x}' y='{y}' width='{width}' height='{height}'");
        let gloss = match self.look {
            BoardLook::Paper => format!("<rect {place} fill='url(#gloss)'/>"),
            BoardLook::Panel | BoardLook::Glass => String::new(),
        };
        let _ = match picture {
            Some(picture) => write!(
                svg,
                "<image {place} preserveAspectRatio='none' xlink:href='{picture}'/>{gloss}"
            ),
            // 画像のファイルが消えていても、紙は残す。
            None => write!(svg, "<rect {place} fill='#cfcabd'/>"),
        };
        let _ = write!(
            svg,
            "<rect {place} fill='none' stroke='#000' stroke-opacity='.16'/>"
        );
    }
}

/// 絵の大きさと、その中のピンの場所。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    pub width: f32,
    pub height: f32,
    pub pin: (f32, f32),
}

fn link_top(look: BoardLook) -> f32 {
    match look {
        BoardLook::Glass => LINK.1,
        _ => LINK_TOP,
    }
}

fn note_top(look: BoardLook) -> f32 {
    match look {
        BoardLook::Glass => NOTE.1,
        _ => NOTE_TOP,
    }
}

/// 写真の上の端。
fn photo_top(look: BoardLook) -> f32 {
    match look {
        BoardLook::Paper | BoardLook::Glass => PHOTO.1,
        BoardLook::Panel => BAND + 6.,
    }
}

/// 貼るたびに違い、同じ紙ではいつも同じ傾き。
fn lean(id: i64) -> f32 {
    let mixed = (id as u64)
        .wrapping_add(1)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let share = (mixed >> 40) as f32 / (1_u32 << 24) as f32;
    // まっすぐに近いと、傾け忘れたように見える。
    let size = LEAN * (0.3 + 0.7 * share);
    if id % 2 == 0 { size } else { -size }
}

pub fn paper_color(paper: Paper) -> &'static str {
    match paper {
        Paper::Yellow => "#ffe481",
        Paper::Pink => "#ffbccb",
        Paper::Blue => "#b3def5",
        Paper::Green => "#c9e8a4",
    }
}

#[derive(Clone, Copy)]
enum Pen {
    Hand,
    Caption,
    Title,
    Site,
}

fn push_text(svg: &mut String, text: &str, at: (f32, f32), size: f32, pen: Pen, look: BoardLook) {
    let (font, more) = match pen {
        Pen::Hand => (HAND, ""),
        Pen::Caption => (HAND, " text-anchor='middle'"),
        Pen::Title => (PRINT, " font-weight='700'"),
        Pen::Site => (PRINT, " fill-opacity='.62'"),
    };
    let (font, ink) = match look {
        BoardLook::Paper => (font, INK),
        BoardLook::Panel => (PRINT, PANEL_INK),
        BoardLook::Glass => (PRINT, "#fff"),
    };
    let _ = write!(
        svg,
        "<text xml:space='preserve' x='{}' y='{}' font-size='{size}' font-family=\"{font}\" \
         fill='{ink}'{more}>{}</text>",
        at.0,
        at.1,
        escape(text)
    );
}

/// めくれた角。角を折り目で折り返した、紙の裏を描く。
fn push_fold(svg: &mut String, (x, y): (f32, f32), fill: &str) {
    let (wide, tall) = FOLD;
    let (from, to) = ((x - wide, y), (x, y - tall));
    // 折り目に直角な、紙の内側への向きと、折り目から角までの長さ。
    let length = wide.hypot(tall);
    let (nx, ny) = (-tall / length, -wide / length);
    let reach = wide * tall / length;
    // 角が、折り目の反対側に来る所。少し丸まっているので、ぴったりよりは手前。
    let along = |far: f32| (x + nx * reach * far, y + ny * reach * far);
    let tip = along(1.86);
    let flap = |(dx, dy): (f32, f32)| {
        let place = |(px, py): (f32, f32)| format!("{:.2} {:.2}", px + dx, py + dy);
        // 辺を外へふくらませると、紙が丸まって見える。
        let bulge = |(ax, ay): (f32, f32), (bx, by): (f32, f32)| {
            place(((ax + bx) / 2. - nx * 1.6, (ay + by) / 2. - ny * 1.6))
        };
        format!(
            "M{}Q{} {}Q{} {}Z",
            place(from),
            bulge(from, tip),
            place(tip),
            bulge(tip, to),
            place(to)
        )
    };
    let gradient = |id: &str, start: (f32, f32), end: (f32, f32), stops: &str| {
        format!(
            "<linearGradient id='{id}' gradientUnits='userSpaceOnUse' x1='{:.2}' y1='{:.2}' \
             x2='{:.2}' y2='{:.2}'>{stops}</linearGradient>",
            start.0, start.1, end.0, end.1
        )
    };
    let _ = write!(
        svg,
        "<defs>{}{}<filter id='soft' x='-50%' y='-50%' width='200%' height='200%'>\
         <feGaussianBlur stdDeviation='2.2'/></filter>\
         <clipPath id='kept'><path d='M0 0H{x}V{}L{} {y}H0Z'/></clipPath></defs>",
        // 裏は、折り目で陰り、丸まった背で光り、先でまた少し陰る。
        gradient(
            "curl",
            along(1.),
            tip,
            "<stop offset='0' stop-color='#000' stop-opacity='.2'/>\
             <stop offset='.22' stop-color='#fff' stop-opacity='.12'/>\
             <stop offset='.5' stop-color='#fff' stop-opacity='.6'/>\
             <stop offset='1' stop-color='#fff' stop-opacity='.24'/>",
        ),
        gradient(
            "gap",
            along(1.),
            (x, y),
            "<stop offset='0' stop-color='#000' stop-opacity='.12'/>\
             <stop offset='1' stop-color='#000' stop-opacity='0'/>",
        ),
        y - tall,
        x - wide,
    );
    let _ = write!(
        svg,
        // 浮いた角の下にできる影、紙に落ちる影、紙の裏。
        "<path d='M{} {y}L{x} {}L{x} {y}Z' fill='url(#gap)'/>\
         <g clip-path='url(#kept)'><path d='{}' fill='#000' fill-opacity='.34' \
         filter='url(#soft)'/></g>\
         <path d='{shape}' fill='{fill}'/><path d='{shape}' fill='url(#curl)'/>",
        x - wide,
        y - tall,
        flap((-1.5, 0.5)),
        shape = flap((0., 0.)),
    );
}

/// 動画だと分かる、再生の印。
fn push_play(svg: &mut String, (x, y): (f32, f32)) {
    let _ = write!(
        svg,
        "<circle cx='{x}' cy='{y}' r='20' fill='#000' fill-opacity='.62'/>\
         <path d='M{} {}l16 9.5l-16 9.5z' fill='#fff'/>",
        x - 5.5,
        y - 9.5,
    );
}

fn escape(text: &str) -> String {
    let mut safe = String::new();
    for c in text.chars() {
        match c {
            '&' => safe += "&amp;",
            '<' => safe += "&lt;",
            '>' => safe += "&gt;",
            // XMLに書けない文字が1つでもあると、紙ごと描けなくなる。
            c if c.is_control() => safe.push(' '),
            c => safe.push(c),
        }
    }
    safe
}

/// 文字の幅。全角1文字を1とする。
fn width_of(c: char) -> f32 {
    match c {
        'i' | 'l' | 'j' | 'I' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' | ' ' => 0.32,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.92,
        'A'..='Z' => 0.7,
        '\u{0}'..='\u{24f}' => 0.58,
        '\u{ff61}'..='\u{ff9f}' => 0.52,
        _ => 1.,
    }
}

/// `width` に収まるように折り返す。`most` 行を超えた分は「…」にする。
fn wrap(text: &str, width: f32, most: usize) -> Vec<String> {
    // 行の頭に来てはいけない文字。
    const TAIL: &str = "、。，．・」』）】〉》！？ーっゃゅょッャュョ…,.!?)]}";
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.trim().lines() {
        let (mut line, mut used) = (String::new(), 0.);
        for c in paragraph.trim_end().chars() {
            let c = if c == '\t' { ' ' } else { c };
            if used + width_of(c) > width && !line.is_empty() && !TAIL.contains(c) {
                // 英単語の途中なら、その単語ごと次の行へ送る。
                let word = |c: char| c.is_ascii_alphanumeric() || c == '\'' || c == '-';
                let kept = line.trim_end_matches(word).len();
                let rest = match word(c) && kept > 0 {
                    true => line.split_off(kept),
                    false => String::new(),
                };
                lines.push(line.trim_end().to_owned());
                used = rest.chars().map(width_of).sum();
                line = rest;
                if c == ' ' && line.is_empty() {
                    continue;
                }
            }
            used += width_of(c);
            line.push(c);
        }
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if lines.len() > most {
        lines.truncate(most);
        if let Some(last) = lines.last_mut() {
            while last.chars().map(width_of).sum::<f32>() + 1. > width && last.pop().is_some() {}
            last.push('…');
        }
    }
    lines
}

// ---- 絵にする ----

/// 描く場所にちょうどよい大きさまで先に縮める。大きいまま傾けると、線がぎざぎざになる。
fn embed(path: &Path, width: f32, height: f32, density: f32) -> anyhow::Result<String> {
    let pixels = |length: f32| ((length * density).ceil() as u32).max(1);
    let picture = image::open(path)?;
    let picture = picture.resize_to_fill(pixels(width), pixels(height), FilterType::Triangle);
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(picture.into_rgb8()).write_to(&mut png, ImageFormat::Png)?;
    Ok(format!("data:image/png;base64,{}", base64(png.get_ref())))
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |ix| u32::from(chunk.get(ix).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for ix in 0..4 {
            text.push(match ix <= chunk.len() {
                true => char::from(LETTERS[(bits >> (18 - ix * 6) & 63) as usize]),
                false => '=',
            });
        }
    }
    text
}

fn draw(sheet: &Sheet, density: f32, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
    let picture = sheet
        .picture()
        .and_then(|(path, width, height)| embed(path, width, height, density).ok());
    let svg = sheet.svg(picture.as_deref());
    let canvas = sheet.canvas();
    let pixels = |length: f32| DevicePixels((length * density).round().max(1.) as i32);
    let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
    let extent = size(pixels(canvas.width), pixels(canvas.height));
    renderer
        .render_parsed(&parsed, SvgSize::ExactSize(extent))
        .ok()
}

/// 拡大のたびに描き直さないように、段階に分ける。
fn density_for(wanted: f32) -> f32 {
    let step = (wanted.max(0.01).log2() * 2. - 0.05).ceil();
    SQRT_2.powf(step).clamp(0.125, 4.)
}

/// 描いた紙。
#[derive(Default)]
pub struct Sheets {
    shown: HashMap<i64, Shown>,
}

struct Shown {
    image: Option<Arc<RenderImage>>,
    wanted: (Sheet, f32),
    _task: Task<()>,
}

impl Sheets {
    pub fn new(cx: &mut Context<Self>) -> Sheets {
        cx.on_release(|this, cx| {
            for image in this.shown.drain().filter_map(|(_, shown)| shown.image) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Sheets::default()
    }

    /// `density` は、紙の長さ1あたりのピクセル。違う大きさの絵が要るときは、できるまで前の絵を返す。
    pub fn show(
        &mut self,
        id: i64,
        sheet: &Sheet,
        density: f32,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let density = density_for(density);
        let known = self.shown.get(&id);
        if known.is_none_or(|shown| shown.wanted.0 != *sheet || shown.wanted.1 != density) {
            let (renderer, wanted) = (cx.svg_renderer(), sheet.clone());
            let drawn = cx.background_spawn(async move { draw(&wanted, density, &renderer) });
            let task = cx.spawn(async move |this, cx| {
                let drawn = drawn.await;
                this.update(cx, |this, cx| {
                    let Some(shown) = this.shown.get_mut(&id) else {
                        return;
                    };
                    if let Some(old) = std::mem::replace(&mut shown.image, drawn) {
                        cx.drop_image(old, None);
                    }
                    cx.notify();
                })
                .ok();
            });
            let image = self.shown.remove(&id).and_then(|shown| shown.image);
            let shown = Shown {
                image,
                wanted: (sheet.clone(), density),
                _task: task,
            };
            self.shown.insert(id, shown);
        }
        self.shown[&id].image.clone()
    }

    pub fn retain(&mut self, keep: impl Fn(i64) -> bool, cx: &mut Context<Self>) {
        self.shown.retain(|&id, shown| {
            let kept = keep(id);
            if let Some(image) = shown.image.take_if(|_| !kept) {
                cx.drop_image(image, None);
            }
            kept
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: i64, text: &str) -> Sheet {
        let scrap = Scrap::Note {
            text: text.into(),
            paper: Paper::Yellow,
        };
        let spot = Spot::default();
        Sheet::of(&Pinned { id, spot, scrap }, BoardLook::Paper)
    }

    #[test]
    fn text_is_wrapped_and_cut() {
        assert_eq!(wrap("あいうえおかき", 5., 9), ["あいうえお", "かき"]);
        // 「。」は、はみ出しても行の頭に来ない。
        assert_eq!(wrap("あいうえお。か", 5., 9), ["あいうえお。", "か"]);
        assert_eq!(wrap("go to castle", 4., 9), ["go to", "castle"]);
        assert_eq!(wrap("あ\n\nい\n\n", 5., 9), ["あ", "", "い"]);
        assert_eq!(
            wrap("あいうえおかきくけこさ", 5., 2),
            ["あいうえお", "かきくけ…"]
        );
        let long = wrap(&"a".repeat(100), 5., 99);
        assert_eq!(long.concat().len(), 100, "区切りのない文字も失わない");
        assert!(wrap("  ", 5., 9).is_empty());
    }

    #[test]
    fn a_leaning_sheet_fits_in_its_picture() {
        for id in 0..40 {
            let sheet = note(id, "x");
            assert!((0.5..=LEAN).contains(&sheet.lean.abs()), "{}", sheet.lean);
            let canvas = sheet.canvas();
            assert!(canvas.width > sheet.width && canvas.height > sheet.height);
            assert!(canvas.pin.0 > 0. && canvas.pin.1 > PIN_INSET);
        }
        assert_eq!(note(3, "x"), note(3, "x"));
    }

    #[test]
    fn any_text_becomes_a_picture() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        for wanted in [0.05, 0.3, 1., 1.5, 9.] {
            let density = density_for(wanted);
            assert!(density >= wanted.min(4.) * 0.97 && density <= 4.);
        }
        let odd = note(1, "<b> & \"x\" ' \u{7} ]]> 🐧");
        let renderer = SvgRenderer::new(Arc::new(()));
        let panel = Sheet {
            look: BoardLook::Panel,
            ..odd.clone()
        };
        for sheet in [odd, panel] {
            let drawn = draw(&sheet, 0.5, &renderer).unwrap();
            assert!(drawn.size(0).width > DevicePixels(80));
        }
    }
}
