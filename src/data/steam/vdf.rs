//! ValveのKeyValues形式。テキスト版と、2種類のバイナリ版 (アプリ情報、パッケージ情報) を読む。

use std::iter::Peekable;
use std::path::Path;
use std::str::Chars;

use anyhow::{Context as _, Result, ensure};

#[derive(Debug)]
pub enum Vdf {
    /// 数値も文字列にして持つ。
    Text(String),
    Map(Vec<(String, Vdf)>),
}

impl Vdf {
    pub fn read(path: &Path) -> Result<Vdf> {
        Ok(Vdf::parse(&String::from_utf8_lossy(&read(path)?)))
    }

    pub fn parse(text: &str) -> Vdf {
        parse_map(&mut text.trim_start_matches('\u{feff}').chars().peekable())
    }

    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Map(entries) => entries,
            Vdf::Text(_) => &[],
        }
    }

    /// Steamはファイルによって大文字小文字が揺れるので区別しない。
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        self.entries()
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value)
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Vdf::Text(text) => Some(text),
            Vdf::Map(_) => None,
        }
    }

    pub fn number(&self, key: &str) -> Option<i64> {
        self.get(key)?.text()?.parse().ok()
    }
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("{} を読めません", path.display()))
}

// ---- テキスト ----

enum Token {
    Text(String),
    Open,
    Close,
}

fn next_token(chars: &mut Peekable<Chars>) -> Option<Token> {
    loop {
        match chars.next()? {
            '{' => return Some(Token::Open),
            '}' => return Some(Token::Close),
            '/' if chars.peek() == Some(&'/') => {
                chars.find(|&c| c == '\n');
            }
            '"' => {
                let mut text = String::new();
                loop {
                    match chars.next()? {
                        '"' => return Some(Token::Text(text)),
                        '\\' => match chars.next()? {
                            'n' => text.push('\n'),
                            't' => text.push('\t'),
                            other => text.push(other),
                        },
                        other => text.push(other),
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_map(chars: &mut Peekable<Chars>) -> Vdf {
    let mut entries = Vec::new();
    while let Some(Token::Text(key)) = next_token(chars) {
        match next_token(chars) {
            Some(Token::Text(value)) => entries.push((key, Vdf::Text(value))),
            Some(Token::Open) => entries.push((key, parse_map(chars))),
            Some(Token::Close) | None => break,
        }
    }
    Vdf::Map(entries)
}

// ---- バイナリ ----

const APPINFO_MAGIC: u32 = 0x0756_442a;
const APPINFO_HEADER: usize = 0x2c;
const APPINFO_ENTRY: usize = 80;
const PACKAGEINFO_MAGIC: u32 = 0x0656_5528;
const SHA1: usize = 20;

/// `appcache/appinfo/appinfo_XX.vdf` を読み、アプリごとに (appid, 中身) を返す。
///
/// 見出し、アプリごとに80バイトの索引、キーの文字列表、本体の順に並ぶ。
pub fn parse_appinfo(bytes: &[u8]) -> Result<Vec<(u32, Vdf)>> {
    let header = |index: usize| -> Result<usize> {
        let value = Reader::at(bytes, index * 4).u32();
        Ok(value.context("アプリ情報が途中で切れています")? as usize)
    };
    ensure!(
        header(0)? as u32 == APPINFO_MAGIC,
        "アプリ情報の形式に対応していません"
    );
    let (count, index_size, keys_size) = (header(4)?, header(5)?, header(7)?);
    ensure!(
        count.checked_mul(APPINFO_ENTRY) == Some(index_size),
        "アプリ情報の形式に対応していません"
    );
    let keys_start = APPINFO_HEADER + index_size;
    let body = keys_start + keys_size;
    let keys: Vec<String> = bytes
        .get(keys_start..body)
        .context("アプリ情報が途中で切れています")?
        .split(|&byte| byte == 0)
        .map(|key| String::from_utf8_lossy(key).into_owned())
        .collect();
    let apps = (0..count).filter_map(|ix| {
        let mut entry = Reader::at(bytes, APPINFO_HEADER + ix * APPINFO_ENTRY);
        let (appid, offset, size) = (entry.u32()?, entry.u32()?, entry.u32()?);
        if size == 0 {
            return None;
        }
        let mut reader = Reader::at(bytes, body + offset as usize + SHA1);
        Some((appid, reader.map(Some(&keys))?))
    });
    Ok(apps.collect())
}

/// `appcache/packageinfo.vdf` を読み、所有しているパッケージごとに (packageid, 中身) を返す。
pub fn parse_packageinfo(bytes: &[u8]) -> Result<Vec<(u32, Vdf)>> {
    let mut reader = Reader::at(bytes, 0);
    ensure!(
        reader.u32() == Some(PACKAGEINFO_MAGIC),
        "パッケージ情報の形式に対応していません"
    );
    reader.skip(4);
    let mut packages = Vec::new();
    while let Some(id) = reader.u32().filter(|&id| id != u32::MAX) {
        // ハッシュ、更新番号、トークン。
        reader.skip(SHA1 + 4 + 8);
        let package = reader
            .map(None)
            .context("パッケージ情報が途中で切れています")?;
        packages.push((id, package));
    }
    Ok(packages)
}

/// 見出しのない、1つの木だけのファイルを読む。実績の記録などに使われている。
pub fn parse_binary(bytes: &[u8]) -> Result<Vdf> {
    Reader::at(bytes, 0)
        .map(None)
        .context("Steamのファイルの形式に対応していません")
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn at(bytes: &'a [u8], position: usize) -> Reader<'a> {
        Reader { bytes, position }
    }

    fn skip(&mut self, count: usize) {
        self.position += count;
    }

    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let end = self.position.checked_add(N)?;
        let value = self.bytes.get(self.position..end)?.try_into().ok()?;
        self.position = end;
        Some(value)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn string(&mut self) -> Option<String> {
        let rest = self.bytes.get(self.position..)?;
        let length = rest.iter().position(|&byte| byte == 0)?;
        self.position += length + 1;
        Some(String::from_utf8_lossy(&rest[..length]).into_owned())
    }

    /// `keys` があれば、キーは文字列表の番号で書かれている。
    fn map(&mut self, keys: Option<&[String]>) -> Option<Vdf> {
        let mut entries = Vec::new();
        loop {
            let [kind] = self.take()?;
            if kind == 8 {
                return Some(Vdf::Map(entries));
            }
            let key = match keys {
                Some(keys) => keys.get(self.u32()? as usize)?.clone(),
                None => self.string()?,
            };
            let value = match kind {
                0 => self.map(keys)?,
                1 => Vdf::Text(self.string()?),
                2 => Vdf::Text(i32::from_le_bytes(self.take()?).to_string()),
                3 => Vdf::Text(f32::from_le_bytes(self.take()?).to_string()),
                7 | 10 => Vdf::Text(u64::from_le_bytes(self.take()?).to_string()),
                _ => return None,
            };
            entries.push((key, value));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 1本だけのアプリ情報ファイルを組み立てる。
    pub fn appinfo(appid: u32, name: &str, japanese: Option<&str>, kind: &str) -> Vec<u8> {
        let keys = b"appinfo\0common\0name\0type\0name_localized\0japanese\0";
        let mut body = vec![0; SHA1];
        let key = |body: &mut Vec<u8>, kind: u8, ix: u32| {
            body.push(kind);
            body.extend(ix.to_le_bytes());
        };
        let text = |body: &mut Vec<u8>, text: &str| {
            body.extend(text.as_bytes());
            body.push(0);
        };
        key(&mut body, 0, 0);
        key(&mut body, 0, 1);
        key(&mut body, 1, 2);
        text(&mut body, name);
        key(&mut body, 1, 3);
        text(&mut body, kind);
        if let Some(japanese) = japanese {
            key(&mut body, 0, 4);
            key(&mut body, 1, 5);
            text(&mut body, japanese);
            body.push(8);
        }
        body.extend([8, 8, 8]);
        let header = [
            APPINFO_MAGIC,
            1,
            0,
            256,
            1,
            APPINFO_ENTRY as u32,
            6,
            keys.len() as u32,
            body.len() as u32,
            0,
            0,
        ];
        let mut file: Vec<u8> = header
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        let mut entry: Vec<u8> = [appid, 0, body.len() as u32]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        entry.resize(APPINFO_ENTRY, 0);
        file.extend(entry);
        file.extend(keys);
        file.extend(body);
        file
    }

    /// パッケージごとに、含まれるappidを並べたファイルを組み立てる。
    pub fn packageinfo(packages: &[(u32, &[u32])]) -> Vec<u8> {
        let mut file = PACKAGEINFO_MAGIC.to_le_bytes().to_vec();
        file.extend([1, 0, 0, 0]);
        for (id, apps) in packages {
            file.extend(id.to_le_bytes());
            file.extend([0; SHA1 + 4 + 8]);
            file.extend(format!("\0{id}\0\0appids\0").as_bytes());
            for (ix, app) in apps.iter().enumerate() {
                file.extend(format!("\u{2}{ix}\0").as_bytes());
                file.extend(app.to_le_bytes());
            }
            file.extend([8, 8, 8]);
        }
        file.extend(u32::MAX.to_le_bytes());
        file
    }

    #[test]
    fn parses_nested_values_escapes_and_comments() {
        let vdf = Vdf::parse(
            r#"// comment
            "Root" { "path" "C:\\Games\\A" "name" "\"Q\" {x}" "Inner" { "n" "42" } "after" "1" }"#,
        );
        let root = vdf.get("root").unwrap();
        assert_eq!(root.get("path").unwrap().text(), Some(r"C:\Games\A"));
        assert_eq!(root.get("name").unwrap().text(), Some(r#""Q" {x}"#));
        assert_eq!(root.get("inner").unwrap().number("n"), Some(42));
        assert_eq!(root.number("after"), Some(1));
    }

    #[test]
    fn tolerates_truncated_text() {
        assert!(Vdf::parse(r#""Root" { "a" "#).get("root").is_some());
        assert!(Vdf::parse("").entries().is_empty());
    }

    #[test]
    fn broken_binary_files_are_errors_and_never_panic() {
        let app = appinfo(10, "Game", None, "game");
        assert_eq!(parse_appinfo(&app).unwrap()[0].0, 10);
        for length in 0..app.len() {
            let _ = parse_appinfo(&app[..length]);
        }
        let package = packageinfo(&[(1, &[10, 20])]);
        assert_eq!(parse_packageinfo(&package).unwrap().len(), 1);
        for length in 0..package.len() {
            let _ = parse_packageinfo(&package[..length]);
        }
        assert!(parse_appinfo(b"").is_err());
        assert!(parse_packageinfo(&[0; 64]).is_err());
    }
}
