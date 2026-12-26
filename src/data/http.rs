//! 通信。使うのは、Riot Gamesの記録を取り込むときと、アニメを探して加えるときだけ。
//!
//! どれも終わるまで呼び出し元を止めるので、画面のスレッドでは呼ばない。

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use serde::de::DeserializeOwned;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body, http::Response};

/// これより大きい画像は、カバーとしておかしい。
const MAX_IMAGE: u64 = 20 * 1024 * 1024;

static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    let tls = TlsConfig::builder()
        // Windowsの証明書を使うので、更新はWindowsに任せられる。
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .https_only(true)
        .http_status_as_error(false)
        .user_agent(concat!("Drawbridge/", env!("CARGO_PKG_VERSION")))
        .tls_config(tls)
        .build()
        .new_agent()
});

/// 返ってきた状態と中身。
pub struct Reply {
    pub status: u16,
    /// 混んでいるときに、待つように言われた時間。
    pub retry_after: Option<Duration>,
    body: Body,
}

impl Reply {
    fn new(response: Response<Body>) -> Reply {
        let seconds = response.headers().get("retry-after");
        let seconds = seconds.and_then(|value| value.to_str().ok()?.parse().ok());
        Reply {
            status: response.status().as_u16(),
            retry_after: seconds.map(Duration::from_secs),
            body: response.into_body(),
        }
    }

    pub fn json<T: DeserializeOwned>(mut self) -> Result<T> {
        self.body.read_json().context("返ってきた内容を読めません")
    }
}

/// 使う側が、どこにつながらなかったのかを書き添える。
fn offline(error: ureq::Error) -> anyhow::Error {
    anyhow!("つながりませんでした（{error}）")
}

/// `headers` に入れた鍵は、エラーの文にも、どこにも書き出さない。
pub fn get(url: &str, headers: &[(&str, &str)]) -> Result<Reply> {
    let mut request = AGENT.get(url);
    for &(name, value) in headers {
        request = request.header(name, value);
    }
    request.call().map(Reply::new).map_err(offline)
}

pub fn post_json(url: &str, body: &serde_json::Value) -> Result<Reply> {
    let sent = AGENT.post(url).send_json(body);
    sent.map(Reply::new).map_err(offline)
}

/// 画像のファイルを、そのまま受け取る。
pub fn image(url: &str) -> Result<Vec<u8>> {
    let mut reply = get(url, &[])?;
    anyhow::ensure!(reply.status == 200, "画像がありません（{}）", reply.status);
    let body = reply.body.with_config().limit(MAX_IMAGE).read_to_vec();
    body.context("画像を受け取れません")
}

/// URLの一部として使えるようにする。
pub fn encode(text: &str) -> String {
    let keep = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
    text.bytes()
        .map(|byte| match keep(byte) {
            true => char::from(byte).to_string(),
            false => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_in_urls() {
        assert_eq!(encode("Ab-1"), "Ab-1");
        assert_eq!(encode("a b/あ"), "a%20b%2F%E3%81%82");
    }
}
