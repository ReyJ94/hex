//! Where the focused window is, for Labs › Edge glow, asked of Hyprland over
//! its request socket (`$XDG_RUNTIME_DIR/hypr/<instance>/.socket.sock`).
//! Wayland itself has no way to ask; elsewhere [`available`] is false and the
//! glow lines the bottom of the display instead.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

/// How long one request may take before the glow gives up on this poll.
const TIMEOUT: Duration = Duration::from_millis(150);
/// The glow overlay's layer-shell namespace, as `edge_glow::install` names it.
pub(crate) const NAMESPACE: &str = "hex-edge-glow";

/// The focused window, in logical points from its monitor's top-left.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Focused {
    /// Hyprland's address for the window: a new one is a focus change.
    pub address: String,
    pub monitor: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Whether it fills its monitor, where the glow has square corners.
    pub fullscreen: bool,
    /// Whether it floats: dragged where Hyprland says it is, never slid
    /// there by the layout.
    pub floating: bool,
}

/// One look at the desktop: the focused window, and the display the glow's
/// own overlay is on (by Hyprland's monitor name), when it is mapped.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sight {
    pub focused: Option<Focused>,
    pub overlay: Option<String>,
}

fn socket() -> Option<PathBuf> {
    let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    let path = PathBuf::from(runtime)
        .join("hypr")
        .join(instance)
        .join(".socket.sock");
    path.exists().then_some(path)
}

/// Whether this session is Hyprland's.
pub(crate) fn available() -> bool {
    socket().is_some()
}

fn request(command: &str) -> Option<serde_json::Value> {
    let mut stream = UnixStream::connect(socket()?).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    stream.write_all(command.as_bytes()).ok()?;
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).ok()?;
    serde_json::from_slice(&reply).ok()
}

/// The windows' corner radius in points (`decoration:rounding`).
pub(crate) fn rounding() -> Option<f32> {
    let option = request("j/getoption decoration:rounding")?;
    option.get("int")?.as_f64().map(|value| value as f32)
}

/// The focused window and where the glow's overlay is; `None` when Hyprland
/// does not answer.
pub(crate) fn look() -> Option<Sight> {
    let window = request("j/activewindow")?;
    let monitors = request("j/monitors")?;
    let layers = request("j/layers")?;
    Some(Sight {
        focused: parse(&window, &monitors),
        overlay: overlay_monitor(&layers),
    })
}

fn pair(value: &serde_json::Value, key: &str) -> Option<(f32, f32)> {
    let pair = value.get(key)?.as_array()?;
    Some((
        pair.first()?.as_f64()? as f32,
        pair.get(1)?.as_f64()? as f32,
    ))
}

fn parse(window: &serde_json::Value, monitors: &serde_json::Value) -> Option<Focused> {
    let (x, y) = pair(window, "at")?;
    let (width, height) = pair(window, "size")?;
    if width < 1.0 || height < 1.0 {
        return None;
    }
    let id = window.get("monitor")?.as_i64()?;
    let monitor = monitors
        .as_array()?
        .iter()
        .find(|monitor| monitor.get("id").and_then(|i| i.as_i64()) == Some(id))?;
    let origin_x = monitor.get("x")?.as_f64()? as f32;
    let origin_y = monitor.get("y")?.as_f64()? as f32;
    let fullscreen = window
        .get("fullscreen")
        .and_then(|f| f.as_i64().or_else(|| f.as_bool().map(i64::from)))
        .unwrap_or(0)
        != 0;
    Some(Focused {
        address: window
            .get("address")
            .and_then(|a| a.as_str())
            .unwrap_or_default()
            .to_owned(),
        monitor: monitor.get("name")?.as_str()?.to_owned(),
        x: x - origin_x,
        y: y - origin_y,
        width,
        height,
        fullscreen,
        floating: window
            .get("floating")
            .and_then(|f| f.as_bool())
            .unwrap_or(false),
    })
}

/// The monitor whose layers hold the glow's overlay.
fn overlay_monitor(layers: &serde_json::Value) -> Option<String> {
    layers.as_object()?.iter().find_map(|(monitor, value)| {
        let levels = value.get("levels")?.as_object()?;
        levels
            .values()
            .filter_map(|level| level.as_array())
            .flatten()
            .any(|layer| layer.get("namespace").and_then(|n| n.as_str()) == Some(NAMESPACE))
            .then(|| monitor.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_the_focused_window_on_its_own_monitor() {
        let window = serde_json::json!({
            "address": "0x5f", "at": [3917, 23], "size": [1820, 1034], "monitor": 1, "fullscreen": 0
        });
        let monitors = serde_json::json!([
            {"id": 0, "name": "HDMI-A-1", "x": 1280, "y": 0},
            {"id": 1, "name": "eDP-1", "x": 3840, "y": 0}
        ]);
        assert_eq!(
            parse(&window, &monitors),
            Some(Focused {
                address: "0x5f".into(),
                monitor: "eDP-1".into(),
                x: 77.0,
                y: 23.0,
                width: 1820.0,
                height: 1034.0,
                fullscreen: false,
                floating: false,
            })
        );
    }

    #[test]
    fn no_focused_window_is_none() {
        let monitors = serde_json::json!([{"id": 0, "name": "eDP-1", "x": 0, "y": 0}]);
        assert_eq!(parse(&serde_json::json!({}), &monitors), None);
    }

    #[test]
    fn finds_the_monitor_holding_the_overlay() {
        let layers = serde_json::json!({
            "HDMI-A-1": {"levels": {"0": [{"namespace": "wallpaper"}]}},
            "eDP-1": {"levels": {"3": [{"namespace": "hex-hud"}, {"namespace": "hex-edge-glow"}]}}
        });
        assert_eq!(overlay_monitor(&layers), Some("eDP-1".into()));
        assert_eq!(overlay_monitor(&serde_json::json!({})), None);
    }
}
