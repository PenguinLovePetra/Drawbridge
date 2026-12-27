//! ボードを実際に描画し、貼る、結ぶ、動かす、外す、をたどる。

use gpui::{ClipboardItem, Entity, Modifiers, MouseButton, TestAppContext, point, px};

use crate::app::Library;
use crate::domain::{Board, Paper, Scrap, Spot, Subject, Yarn};
use crate::ui::tests::Ui;
use crate::ui::theme::set_theme;

fn board(ui: &mut Ui) -> Board {
    let library: Entity<Library> = ui.library_entity();
    let board = library.update(&mut ui.cx, |library, cx| {
        library.board(Subject::Game(1), cx)
    });
    board.unwrap()
}

fn text(scrap: &Scrap) -> &str {
    match scrap {
        Scrap::Photo { caption, .. } => caption,
        Scrap::Link { title, .. } => title,
        Scrap::Note { text, .. } => text,
    }
}

/// メモを、`spots` に1枚ずつ貼ったボードを開く。
async fn open(cx: &mut TestAppContext, spots: &[(f32, f32)]) -> Ui {
    let mut ui = Ui::open(cx, &["A"]).await;
    let library = ui.library_entity();
    library.update(&mut ui.cx, |library, cx| {
        for (ix, &(x, y)) in spots.iter().enumerate() {
            let text = format!("メモ{}", ix + 1);
            assert!(library.pin_note(Subject::Game(1), Spot::new(x, y), &text, Paper::Pink, cx));
        }
    });
    ui.click("game-1");
    ui.click("open-board");
    assert!(ui.exists("board"));
    ui
}

#[gpui::test]
async fn text_is_pasted_and_rewritten(cx: &mut TestAppContext) {
    let mut ui = open(cx, &[]).await;
    let copy = ClipboardItem::new_string("  右の扉から入る\r\n鍵は宝箱 ".into());
    ui.cx.write_to_clipboard(copy);
    ui.press("ctrl-v");
    ui.press("ctrl-v");
    let items = board(&mut ui).items;
    assert_eq!(items.len(), 2);
    assert_eq!(text(&items[0].scrap), "右の扉から入る\n鍵は宝箱");
    assert_ne!(items[0].spot, items[1].spot, "重ねて貼らない");

    let id = items[1].id;
    ui.click(&format!("piece-{id}"));
    ui.click("paper-green");
    ui.type_into("board-text", "左の扉");
    ui.click("ok");
    let rewritten = Scrap::Note {
        text: "左の扉".into(),
        paper: Paper::Green,
    };
    assert_eq!(board(&mut ui).item(id).unwrap().scrap, rewritten);

    // 空のメモは貼れない。
    ui.click("board-pin");
    ui.click("menu-メモ");
    ui.click("ok");
    assert!(ui.exists("board-text"));
    ui.press("escape");
    assert_eq!(board(&mut ui).items.len(), 2);
}

#[gpui::test]
async fn pins_are_tied_by_dragging_and_by_clicking(cx: &mut TestAppContext) {
    let mut ui = open(cx, &[(0., 0.), (300., 0.), (600., 200.)]).await;
    ui.drag("pin-1", "piece-2");
    ui.click("pin-3");
    ui.click("piece-2");
    assert!(!ui.exists("board-text"), "結ぶために押したメモは開かない");
    let (a, b) = (Yarn::new(1, 2).unwrap(), Yarn::new(2, 3).unwrap());
    assert_eq!(board(&mut ui).yarns, [a, b]);

    // 何もない所で放すと、結ばない。
    ui.drag("pin-1", "zoom-fit");
    ui.click("pin-1");
    ui.press("escape");
    assert_eq!(board(&mut ui).yarns.len(), 2);

    // 紐にマウスを乗せると、外すボタンが出る。
    let ends = ["pin-1", "pin-2"].map(|id| ui.place(id).center());
    let middle = point((ends[0].x + ends[1].x) / 2., ends[0].y);
    let mut found = false;
    for down in 0..60 {
        let at = middle + point(px(0.), px(down as f32));
        ui.cx.simulate_mouse_move(at, None, Modifiers::default());
        found = ui.exists("untie");
        if found {
            break;
        }
    }
    assert!(found, "紐が見つからない");
    ui.click("untie");
    assert_eq!(board(&mut ui).yarns, [b]);
    ui.click("toast-action-0");
    assert_eq!(board(&mut ui).yarns, [a, b]);
}

/// 紐ではなく線でつなぐスタイルでは、札の縁の口から引く。
#[gpui::test]
async fn cards_are_wired_from_their_ports(cx: &mut TestAppContext) {
    for style in ["signal", "glass"] {
        let mut ui = open(cx, &[(0., 0.), (300., 0.)]).await;
        let library = ui.library_entity();
        library.update(&mut ui.cx, |library, cx| {
            library.change_settings(cx, |settings| settings.style = style.into());
            set_theme(library.settings(), cx);
        });
        ui.cx.run_until_parked();
        assert!(!ui.exists("pin-1") && ui.exists("port-1-Top"), "{style}");
        ui.drag("port-1-Right", "piece-2");
        let yarn = Yarn::new(1, 2).unwrap();
        assert_eq!(board(&mut ui).yarns, [yarn], "{style}");

        // 向かい合う口を、まっすぐつないでいる。
        let ends = ["port-1-Right", "port-2-Left"].map(|id| ui.place(id).center());
        let middle = point((ends[0].x + ends[1].x) / 2., (ends[0].y + ends[1].y) / 2.);
        ui.cx
            .simulate_mouse_move(middle, None, Modifiers::default());
        ui.click("untie");
        assert_eq!(board(&mut ui).yarns, [], "{style}");
    }
}

#[gpui::test]
async fn pieces_are_moved_and_come_back_after_being_removed(cx: &mut TestAppContext) {
    let mut ui = open(cx, &[(0., 0.), (300., 0.)]).await;
    let library = ui.library_entity();
    library.update(&mut ui.cx, |library, cx| {
        library.tie(Yarn::new(1, 2).unwrap(), cx);
    });
    let before = board(&mut ui);
    let from = ui.place("piece-1").center();
    let to = from + point(px(40.), px(90.));
    let none = Modifiers::default();
    ui.cx.simulate_mouse_down(from, MouseButton::Left, none);
    ui.cx.simulate_mouse_move(to, MouseButton::Left, none);
    ui.cx.simulate_mouse_up(to, MouseButton::Left, none);
    assert!(!ui.exists("board-text"), "動かしただけでは開かない");
    let moved = ui.place("piece-1").center() - from;
    assert!((moved.x - px(40.)).abs() < px(1.) && (moved.y - px(90.)).abs() < px(1.));
    let after = board(&mut ui);
    assert!(after.item(1).unwrap().spot.y > before.item(1).unwrap().spot.y);
    assert_eq!(after.items.last().unwrap().id, 1, "手前に来る");

    ui.right_click("piece-1");
    ui.click("menu-ボードから外す");
    assert!(!ui.exists("piece-1") && board(&mut ui).yarns.is_empty());
    ui.click("toast-action-0");
    assert_eq!(board(&mut ui), after);
}

#[gpui::test]
async fn going_back_leaves_the_board_before_the_game(cx: &mut TestAppContext) {
    let mut ui = open(cx, &[(0., 0.)]).await;
    assert!(!ui.exists("game-status"), "隠れた詳細は選べない");
    ui.press("alt-left");
    assert!(!ui.exists("board") && ui.exists("game-status"));
    ui.click("open-board");
    ui.click("board-back");
    assert!(ui.exists("open-board"));
    ui.press("alt-left");
    assert!(ui.exists("game-1") && !ui.exists("open-board"));
}

#[gpui::test]
async fn pictures_are_pinned_and_seen(cx: &mut TestAppContext) {
    let mut ui = open(cx, &[]).await;
    let picture = image::RgbImage::new(64, 36);
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, png.into_inner());
    ui.cx.write_to_clipboard(ClipboardItem::new_image(&image));
    ui.press("ctrl-v");
    let found = board(&mut ui).items.remove(0);
    let Scrap::Photo { picture, .. } = &found.scrap else {
        panic!("写真にならない");
    };
    assert!(picture.file.is_file() && picture.ratio == 0.5625);
    ui.click("piece-1");
    assert!(ui.exists("viewer"));
    ui.press("alt-left");
    assert!(
        !ui.exists("viewer") && ui.exists("board"),
        "写真だけを閉じる"
    );
    ui.right_click("piece-1");
    ui.click("menu-写真に書く");
    ui.type_into("board-text", "最初の街");
    ui.press("enter");
    assert_eq!(text(&board(&mut ui).items[0].scrap), "最初の街");
}
