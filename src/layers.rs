//! 層の決まりを確かめるテスト。
//!
//! `domain` ← `data` ← `app` ← `ui` の順に、左のものだけを使う。画面が保存先に直接触ると、
//! 同じ決まりが画面と保存の両方に書かれて食い違うので、ここで止める。

use std::path::{Path, PathBuf};

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn each_layer_uses_only_the_layers_below_it() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let layers: [(&str, &[&str]); 4] = [
        (
            "domain",
            &[
                "crate::data",
                "crate::app",
                "crate::ui",
                "gpui::",
                "rusqlite::",
            ],
        ),
        ("data", &["crate::app", "crate::ui", "gpui::"]),
        ("app", &["crate::ui", "rusqlite::"]),
        ("ui", &["crate::data", "rusqlite::"]),
    ];
    for (layer, forbidden) in layers {
        let mut files = vec![src.join(layer).with_extension("rs")];
        files.retain(|file| file.is_file());
        sources(&src.join(layer), &mut files);
        assert!(files.len() > 1, "{layer} が見つからない");
        for file in files {
            // 画面のテストだけは、準備のために保存先を直接使う。
            if file.ends_with("ui/tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap();
            for name in forbidden {
                assert!(
                    !code.contains(name),
                    "{} が {name} を使っている",
                    file.display()
                );
            }
        }
    }
}
