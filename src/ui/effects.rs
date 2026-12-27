//! 動きを止めるかどうか。飾りの動きも、必ず `cx.reduce_motion()` を見て止める。

use gpui::App;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use crate::domain::Motion;

pub fn set_motion(motion: Motion, cx: &mut App) {
    let moving = match motion {
        Motion::System => animations_enabled(),
        Motion::On => true,
        Motion::Off => false,
    };
    // 画面のテストでは、動きの途中を押してしまわないように、いつも止めておく。
    cx.set_reduce_motion(!moving || cfg!(test));
    cx.refresh_windows();
}

/// Windowsの「アニメーション効果」の設定。
fn animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    // SAFETY: この項目はBOOLを1つ書き込むだけで、書き込み先は呼び出しの間有効。
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0);
    }
    enabled != 0
}

/// Windowsの「透明効果」の設定。
pub fn transparency_enabled() -> bool {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(KEY);
    let value = key.and_then(|key| key.get_value::<u32, _>("EnableTransparency"));
    value.is_ok_and(|value| value != 0)
}
