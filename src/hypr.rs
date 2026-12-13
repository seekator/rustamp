//! Hyprland ignores size requests from Wayland clients, so ask the compositor to resize our
//! floating window. Tiled windows are left alone. Does nothing outside Hyprland.

use std::process::Command;
use std::sync::Mutex;

fn hyprctl(args: &[&str]) -> Option<String> {
    let out = Command::new("hyprctl").args(args).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Position and address of this process's player window, tiled ones only if `tiled_too`.
fn own_window(clients: &str, pid: u32, tiled_too: bool) -> Option<(String, i64, i64)> {
    let clients: serde_json::Value = serde_json::from_str(clients).ok()?;
    let c = clients.as_array()?.iter().find(|c| {
        c["pid"].as_u64() == Some(pid as u64) && c["class"] == "rustamp" && (tiled_too || c["floating"] == true)
    })?;
    let address = c["address"].as_str()?;
    // Only the hex address is interpolated into the command below.
    let hex = address.strip_prefix("0x")?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((address.to_string(), c["at"][0].as_i64()?, c["at"][1].as_i64()?))
}

/// Whether there is a Hyprland to talk to.
pub fn available() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

/// Resizes the player if it floats.
pub fn resize(width: u32, height: u32) {
    apply(width, height, false);
}

/// Makes the player float again after it was tiled, and gives it its size back.
pub fn float(width: u32, height: u32) {
    apply(width, height, true);
}

fn apply(width: u32, height: u32, make_floating: bool) {
    if !available() {
        return;
    }
    std::thread::spawn(move || {
        // One resize at a time, so quick toggles are applied in order.
        static BUSY: Mutex<()> = Mutex::new(());
        let _guard = BUSY.lock();
        if make_floating {
            let Some(clients) = hyprctl(&["clients", "-j"]) else {
                return;
            };
            let Some((addr, ..)) = own_window(&clients, std::process::id(), true) else {
                return;
            };
            let lua = format!("hl.dsp.window.float({{ action = \"enable\", window = \"address:{addr}\" }})");
            if !hyprctl(&["dispatch", &lua]).is_some_and(|o| o.trim() == "ok") {
                hyprctl(&["dispatch", "setfloating", &format!("address:{addr}")]);
            }
        }
        let Some(clients) = hyprctl(&["clients", "-j"]) else {
            return;
        };
        let Some((addr, x, y)) = own_window(&clients, std::process::id(), false) else {
            return;
        };
        let window = format!("window = \"address:{addr}\"");
        let lua = format!("hl.dsp.window.resize({{ x = {width}, y = {height}, {window} }})");
        let ok = hyprctl(&["dispatch", &lua]).is_some_and(|o| o.trim() == "ok");
        if ok {
            // Keep the top-left corner where it was, like the original player.
            hyprctl(&[
                "dispatch",
                &format!("hl.dsp.window.move({{ x = {x}, y = {y}, {window} }})"),
            ]);
        } else {
            // Hyprland with the classic (hyprlang) configuration.
            hyprctl(&[
                "dispatch",
                "resizewindowpixel",
                &format!("exact {width} {height},address:{addr}"),
            ]);
            hyprctl(&["dispatch", "movewindowpixel", &format!("exact {x} {y},address:{addr}")]);
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn picks_only_own_floating_window() {
        let json = r#"[
            {"pid":7,"class":"rustamp","floating":false,"address":"0xab","at":[1,2]},
            {"pid":8,"class":"rustamp","floating":true,"address":"0xcd","at":[3,4]}
        ]"#;
        assert_eq!(super::own_window(json, 7, false), None);
        assert_eq!(super::own_window(json, 7, true), Some(("0xab".into(), 1, 2)));
        assert_eq!(super::own_window(json, 8, false), Some(("0xcd".into(), 3, 4)));
        assert_eq!(super::own_window("garbage", 8, true), None);
    }
}
