//! AniListからアニメを探す。公開されている検索だけを使うので、アカウントも鍵もいらない。

use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::json;

use super::http;
use crate::domain::FoundAnime;

const API: &str = "https://graphql.anilist.co";
const QUERY: &str = "
query ($search: String) {
  Page(perPage: 20) {
    media(search: $search, type: ANIME, isAdult: false, sort: SEARCH_MATCH) {
      id
      title { native romaji }
      format
      episodes
      duration
      season
      seasonYear
      startDate { year }
      coverImage { extraLarge medium }
      studios(isMain: true) { nodes { name } }
    }
  }
}";

pub fn page_url(id: u32) -> String {
    format!("https://anilist.co/anime/{id}")
}

pub fn search(text: &str) -> Result<Vec<FoundAnime>> {
    let body = json!({ "query": QUERY, "variables": { "search": text } });
    let reply = http::post_json(API, &body)?;
    match reply.status {
        200 => Ok(read(reply.json()?)),
        429 => bail!("AniListが混んでいます。1分ほど待ってから、もう一度探してください"),
        status => bail!("AniListで探せませんでした（{status}）"),
    }
}

#[derive(Deserialize)]
struct Found {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    #[serde(rename = "Page")]
    page: Page,
}

#[derive(Deserialize)]
struct Page {
    media: Vec<Media>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    id: u32,
    title: Title,
    format: Option<String>,
    episodes: Option<u32>,
    duration: Option<u32>,
    season: Option<String>,
    season_year: Option<u32>,
    start_date: Option<Date>,
    cover_image: Cover,
    studios: Studios,
}

#[derive(Deserialize)]
struct Title {
    native: Option<String>,
    romaji: Option<String>,
}

#[derive(Deserialize)]
struct Date {
    year: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cover {
    extra_large: Option<String>,
    medium: Option<String>,
}

#[derive(Deserialize)]
struct Studios {
    nodes: Vec<Studio>,
}

#[derive(Deserialize)]
struct Studio {
    name: String,
}

fn read(found: Found) -> Vec<FoundAnime> {
    let media = found.data.page.media.into_iter();
    media
        .filter_map(|media| {
            let year = media.season_year;
            let year = year.or(media.start_date.and_then(|date| date.year));
            let season = match media.season.as_deref() {
                Some("WINTER") => "冬",
                Some("SPRING") => "春",
                Some("SUMMER") => "夏",
                Some("FALL") => "秋",
                _ => "",
            };
            let studio = media.studios.nodes.into_iter().next();
            Some(FoundAnime {
                anilist_id: media.id,
                title: media.title.native.or(media.title.romaji)?,
                thumbnail_url: media.cover_image.medium.unwrap_or_default(),
                cover_url: media.cover_image.extra_large.unwrap_or_default(),
                format: match media.format.as_deref() {
                    Some("TV" | "TV_SHORT") => "TV",
                    Some("MOVIE") => "映画",
                    Some("OVA") => "OVA",
                    Some("ONA") => "配信",
                    Some("SPECIAL") => "特別編",
                    Some("MUSIC") => "MV",
                    _ => "",
                },
                episodes: media.episodes.filter(|&episodes| episodes > 0),
                minutes: media.duration.filter(|&minutes| minutes > 0),
                season: year.map_or(String::new(), |year| format!("{year}年{season}")),
                studio: studio.map_or(String::new(), |studio| studio.name),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_read_even_when_parts_are_missing() {
        let found = json!({"data": {"Page": {"media": [
            {
                "id": 154587, "title": {"native": "葬送のフリーレン", "romaji": "Sousou no Frieren"},
                "format": "TV", "episodes": 28, "duration": 24, "season": "FALL", "seasonYear": 2023,
                "startDate": {"year": 2023},
                "coverImage": {"extraLarge": "https://a/large.jpg", "medium": "https://a/small.jpg"},
                "studios": {"nodes": [{"name": "MADHOUSE"}]},
            },
            {
                "id": 1, "title": {"native": null, "romaji": "New Movie"},
                "format": "MOVIE", "episodes": null, "duration": null, "season": null,
                "seasonYear": null, "startDate": {"year": null},
                "coverImage": {"extraLarge": null, "medium": null}, "studios": {"nodes": []},
            },
            {
                "id": 2, "title": {"native": null, "romaji": null},
                "format": null, "episodes": null, "duration": null, "season": null,
                "seasonYear": null, "startDate": null,
                "coverImage": {"extraLarge": null, "medium": null}, "studios": {"nodes": []},
            },
        ]}}});
        let found = read(serde_json::from_value(found).unwrap());
        assert_eq!(found.len(), 2);
        assert_eq!(
            (&*found[0].title, &*found[0].season),
            ("葬送のフリーレン", "2023年秋")
        );
        assert_eq!(
            (found[0].episodes, &*found[0].studio),
            (Some(28), "MADHOUSE")
        );
        assert_eq!((&*found[1].title, found[1].format), ("New Movie", "映画"));
        assert_eq!((found[1].episodes, &*found[1].season), (None, ""));
    }
}
