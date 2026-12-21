//! LunaVisuals for Starling (Sunrise mod API, `.smod`).
//!
//! * An "Open menu" key (F7, or Right Shift) registered in Options > Controls. On a phone, add a
//!   Custom Button in Starling's Touch Controls that holds/toggles this mod's key.
//! * A touch-friendly menu screen: tabs (Visuals / World / Combat / HUD / Settings), tap toggles, drag sliders,
//!   swipe to scroll. Drawn in `screen_render_post`, driven by the `screen_mouse_*_pre` hooks (the API of the
//!   Sunrise build 9425651 that cargo-sunrise-mod pins; it has no ScreenWidget trait).
//! * Features wired so far: watermark HUD, orange fog tint, optional player glow.
//! Mod id in `sunrise-mod.toml` MUST be `lunavisuals` (it names the screen, see ID).
use mod_api::prelude::*;
use mod_api::{
    self, ClientHost, ClientTickPreEvent, ComputeFogColorEvent, DrawContext, EntityOutlineEvent, Flow, Hooks,
    InputKeyEvent, KeyAction, KeyRegistration, Registrar, RegistrationContext, RenderGuiPostEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent, ScreenMouseDraggedPreEvent,
    ScreenMouseScrolledPreEvent, ScreenRenderPostEvent, ScreenClosingEvent,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    Mutex,
};

const ID: &str = "lunavisuals";
const DEFAULT_KEY: &str = "key.keyboard.f7";

// ---- palette (0xAARRGGBB) ----
const ORANGE: u32 = 0xFFFF_6B00; // #FF6B00
const AMBER: u32 = 0xFFFF_9E00; // #FF9E00
const GLASS_TOP: u32 = 0xE016_1618; // #161618
const GLASS_BOT: u32 = 0xE80D_0D0D; // #0D0D0D
const ROW_BG: u32 = 0xA01C_1C20;
const TRACK_OFF: u32 = 0xFF3A_3A40;
const TEXT: u32 = 0xFFF0_F0F2;
const DIM: u32 = 0xFF9A_9AA2;

// ---------------------------------------------------------------- shared settings
struct State {
    watermark: AtomicBool,
    fog_on: AtomicBool,
    fog_strength: AtomicU32, // f32 bits, 0..1
    glow: AtomicBool,
}
impl Default for State {
    fn default() -> Self {
        let s = State { watermark: AtomicBool::new(true), fog_on: AtomicBool::new(true), fog_strength: AtomicU32::new(0), glow: AtomicBool::new(false) };
        s.set_fog(0.35);
        s
    }
}
impl State {
    fn fog(&self) -> f32 { f32::from_bits(self.fog_strength.load(Relaxed)) }
    fn set_fog(&self, v: f32) { self.fog_strength.store(v.clamp(0.0, 1.0).to_bits(), Relaxed) }
    fn reset(&self) {
        let d = State::default();
        self.watermark.store(d.watermark.load(Relaxed), Relaxed);
        self.fog_on.store(d.fog_on.load(Relaxed), Relaxed);
        self.set_fog(d.fog());
        self.glow.store(d.glow.load(Relaxed), Relaxed);
    }
}

// ---------------------------------------------------------------- menu model
enum Kind {
    Toggle(fn(&State) -> bool, fn(&State, bool)),
    Slider(fn(&State) -> f32, fn(&State, f32)), // value 0..1
    Soon,
    Info,
    Reset,
}
struct Row { name: &'static str, desc: &'static str, kind: Kind }

const TABS: [&str; 5] = ["Visuals", "World", "Combat", "HUD", "Settings"];

fn rows(tab: usize) -> Vec<Row> {
    let soon = |name, desc| Row { name, desc, kind: Kind::Soon };
    match tab {
        0 => vec![
            Row { name: "CustomFog", desc: "Orange fog tint", kind: Kind::Toggle(|s| s.fog_on.load(Relaxed), |s, v| s.fog_on.store(v, Relaxed)) },
            Row { name: "Fog strength", desc: "", kind: Kind::Slider(|s| s.fog(), |s, v| s.set_fog(v)) },
            soon("JumpCircles", "Needs more API checking"),
            soon("BlockOverlay", "Needs more API checking"),
            soon("ViewModel", "Needs more API checking"),
        ],
        1 => vec![soon("TimeChanger", "No client sky hook in Sunrise"), soon("Weather", "No client sky hook in Sunrise"), soon("Fullbright", "Not available yet")],
        2 => vec![
            Row { name: "PlayerGlow", desc: "Orange outline on players", kind: Kind::Toggle(|s| s.glow.load(Relaxed), |s, v| s.glow.store(v, Relaxed)) },
            soon("PlayerESP", "Needs more API checking"),
            soon("Tracers", "Needs more API checking"),
            soon("TargetHUD", "Needs more API checking"),
        ],
        3 => vec![
            Row { name: "Watermark", desc: "LunaVisuals logo badge", kind: Kind::Toggle(|s| s.watermark.load(Relaxed), |s, v| s.watermark.store(v, Relaxed)) },
            soon("PotionHUD", "Not written yet"),
            soon("ArmorHUD", "Not written yet"),
            soon("Keystrokes", "Not written yet"),
        ],
        _ => vec![
            Row { name: "Menu key", desc: "", kind: Kind::Info },
            Row { name: "Reset all settings", desc: "Tap to restore defaults", kind: Kind::Reset },
        ],
    }
}

#[derive(Default)]
struct Ui { tab: usize, scroll: f32, size: [f32; 2], press: bool, moved: f32, slider: Option<usize> }

// ---------------------------------------------------------------- layout
const HEADER: f32 = 22.0;
const TAB_H: f32 = 18.0;
const ROW_H: f32 = 26.0;

fn panel(size: [f32; 2]) -> [f32; 4] {
    let w = (size[0] - 16.0).clamp(120.0, 320.0);
    let h = (size[1] - 16.0).clamp(100.0, 230.0);
    [(size[0] - w) / 2.0, (size[1] - h) / 2.0, w, h]
}
fn content(p: [f32; 4]) -> (f32, f32) { (p[1] + HEADER + TAB_H + 4.0, p[1] + p[3] - 6.0) } // top, bottom
fn inside(m: [f32; 2], r: [f32; 4]) -> bool { m[0] >= r[0] && m[0] <= r[0] + r[2] && m[1] >= r[1] && m[1] <= r[1] + r[3] }

const PAUSE_BUTTON: [f32; 4] = [6.0, 6.0, 86.0, 20.0];
const SHIFT: &str = "key.keyboard.right.shift";

fn menu_key(host: &dyn ClientHost) -> String {
    let Some((key, mods)) = host.mod_key(ID, "menu") else { return DEFAULT_KEY.into() };
    let mut label = String::new();
    if mods.bits & 2 != 0 { label.push_str("Ctrl+"); }
    if mods.bits & 4 != 0 { label.push_str("Alt+"); }
    if mods.bits & 1 != 0 { label.push_str("Shift+"); }
    label + &pretty_key(&key)
}
fn pretty_key(k: &str) -> String { k.trim_start_matches("key.keyboard.").trim_start_matches("key.").replace('.', " ").to_uppercase() }

fn ctext(d: &mut dyn DrawContext, s: &str, cx: f32, y: f32, col: u32) {
    let w = d.text_width(s);
    d.text(s, [cx - w / 2.0, y], col, false);
}
fn crescent(d: &mut dyn DrawContext, cx: f32, cy: f32, r: f32, col: u32) {
    let (ox, ri) = (r * 0.45, r * 0.82);
    let mut dy = -r;
    while dy <= r {
        let outer = (r * r - dy * dy).max(0.0).sqrt();
        let mut right = outer;
        if dy.abs() < ri { right = right.min(ox - (ri * ri - dy * dy).sqrt()); }
        if right > -outer { d.fill([cx - outer, cy + dy, right + outer, 1.0], col); }
        dy += 1.0;
    }
}

// ---------------------------------------------------------------- the mod
#[derive(Default)]
struct Mod { state: State, ui: Mutex<Ui>, close: AtomicBool,
    pending: AtomicBool,
    held: AtomicBool,
    overlay: AtomicBool,
    refused: AtomicBool,
}

fn row_rect(p: [f32; 4], i: usize, scroll: f32) -> [f32; 4] {
    let (top, _) = content(p);
    [p[0] + 6.0, top + i as f32 * ROW_H - scroll, p[2] - 12.0, ROW_H - 3.0]
}
fn max_scroll(p: [f32; 4], n: usize) -> f32 { let (top, bot) = content(p); (n as f32 * ROW_H - (bot - top)).max(0.0) }
fn slider_value(r: [f32; 4], mx: f32) -> f32 { ((mx - (r[0] + 8.0)) / (r[2] - 16.0)).clamp(0.0, 1.0) }
fn slider_track(r: [f32; 4]) -> [f32; 4] { [r[0] + 8.0, r[1] + 17.0, r[2] - 16.0, 4.0] }

impl Mod {
    fn visible(&self, host: &dyn ClientHost, screen: &str) -> bool {
        (screen == "paused" && self.overlay.load(Relaxed)) || host.mod_screen() == Some(ID)
    }

    fn reset_input(&self) {
        if let Ok(mut ui) = self.ui.lock() {
            ui.scroll = 0.0;
            ui.press = false;
            ui.slider = None;
            ui.moved = 0.0;
        }
    }

    fn tap(&self, ui: &mut Ui, m: [f32; 2]) {
        let p = panel(ui.size);
        if !inside(m, p) { self.close.store(true, Relaxed); return; }
        let tw = p[2] / 5.0;
        for t in 0..5 {
            if inside(m, [p[0] + tw * t as f32, p[1] + HEADER, tw, TAB_H]) { ui.tab = t; ui.scroll = 0.0; return; }
        }
        let (top, bot) = content(p);
        if m[1] < top || m[1] > bot { return; }
        for (i, row) in rows(ui.tab).iter().enumerate() {
            if !inside(m, row_rect(p, i, ui.scroll)) { continue; }
            match &row.kind {
                Kind::Toggle(get, set) => set(&self.state, !get(&self.state)),
                Kind::Reset => self.state.reset(),
                _ => {}
            }
            return;
        }
    }

    fn draw_menu(&self, host: &dyn ClientHost, d: &mut dyn DrawContext, ui: &Ui) {
        let size = ui.size;
        let p = panel(size);
        d.fill([0.0, 0.0, size[0], size[1]], 0x7000_0000); // dim the world

        for i in (1..=3).rev() {
            let e = i as f32;
            d.fill([p[0] - e, p[1] - e, p[2] + 2.0 * e, p[3] + 2.0 * e], (((0x16 * (4 - i)) as u32) << 24) | 0x00FF_6B00);
        }
        d.fill_gradient(p, GLASS_TOP, GLASS_BOT);
        crescent(d, p[0] + 12.0, p[1] + HEADER * 0.5, 6.0, AMBER);
        d.text("LunaVisuals", [p[0] + 24.0, p[1] + 7.0], TEXT, true);
        let hint = String::from("Tap outside to close");
        let hw = d.text_width(&hint) * 0.7;
        d.text_scaled(&hint, [p[0] + p[2] - hw - 6.0, p[1] + 9.0], 0.7, DIM, false);

        let tw = p[2] / 5.0;
        for (t, name) in TABS.iter().enumerate() {
            let cx = p[0] + tw * (t as f32 + 0.5);
            ctext(d, name, cx, p[1] + HEADER + 5.0, if t == ui.tab { AMBER } else { DIM });
            if t == ui.tab { d.fill_gradient([p[0] + tw * t as f32 + 4.0, p[1] + HEADER + TAB_H - 2.0, tw - 8.0, 2.0], ORANGE, AMBER); }
        }

        let (top, bot) = content(p);
        for (i, row) in rows(ui.tab).iter().enumerate() {
            let r = row_rect(p, i, ui.scroll);
            if r[1] < top - 1.0 || r[1] + r[3] > bot + 1.0 { continue; } // only fully visible rows
            let on = matches!(&row.kind, Kind::Toggle(get, _) if get(&self.state));
            d.fill(r, ROW_BG);
            if on { d.fill_gradient(r, 0x30FF_6B00, 0x08FF_6B00); d.fill([r[0], r[1], 2.0, r[3]], ORANGE); }
            let soon = matches!(row.kind, Kind::Soon);
            d.text(row.name, [r[0] + 6.0, r[1] + 3.0], if soon { DIM } else { TEXT }, false);
            match &row.kind {
                Kind::Toggle(get, _) => {
                    let sw = [r[0] + r[2] - 28.0, r[1] + 6.0, 22.0, 10.0];
                    let v = get(&self.state);
                    d.fill(sw, if v { ORANGE } else { TRACK_OFF });
                    d.fill([if v { sw[0] + 12.0 } else { sw[0] + 2.0 }, sw[1] + 1.0, 8.0, 8.0], 0xFFFF_FFFF);
                    if !row.desc.is_empty() { d.text_scaled(row.desc, [r[0] + 6.0, r[1] + 14.0], 0.7, DIM, false); }
                }
                Kind::Slider(get, _) => {
                    let t = slider_track(r);
                    let v = get(&self.state);
                    d.fill(t, TRACK_OFF);
                    d.fill_gradient([t[0], t[1], t[2] * v, t[3]], ORANGE, AMBER);
                    d.fill([t[0] + t[2] * v - 2.0, t[1] - 3.0, 4.0, t[3] + 6.0], 0xFFFF_FFFF);
                    let s = format!("{:.0}%", v * 100.0);
                    let sw = d.text_width(&s) * 0.8;
                    d.text_scaled(&s, [r[0] + r[2] - sw - 6.0, r[1] + 4.0], 0.8, AMBER, false);
                }
                Kind::Soon => d.text_scaled(&format!("{} - soon", row.desc), [r[0] + 6.0, r[1] + 14.0], 0.7, DIM, false),
                Kind::Info => d.text(&pretty_key(&menu_key(host)), [r[0] + 6.0, r[1] + 14.0], AMBER, false),
                Kind::Reset => d.text_scaled(row.desc, [r[0] + 6.0, r[1] + 14.0], 0.7, DIM, false),
            }
        }
    }
}

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    /// The rebindable "open menu" key; it shows up in Options > Controls (and Starling's custom buttons can hold it).
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        registrar.register_key_mapping(KeyRegistration::new("menu", DEFAULT_KEY));
    }

    // Coalesce physical events and mapping clicks before changing screens.
    fn input_key(&self, host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        if event.action != KeyAction::Press { return; }
        let matches_menu = match host.mod_key(ID, "menu") {
            Some((key, mods)) => key != "key.keyboard.unknown" && event.key == key.as_str()
                && (event.modifiers & mods.bits) == mods.bits,
            None => event.key == DEFAULT_KEY,
        };
        if (matches_menu || event.key == SHIFT) && (host.playing() || host.mod_screen() == Some(ID)) {
            self.pending.store(true, Relaxed);
        }
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        let clicked = host.consume_click(ID, "menu");
        let down = host.is_down(ID, "menu") || host.is_key_down(SHIFT);
        let was_down = self.held.swap(down, Relaxed);
        let pressed = self.pending.swap(false, Relaxed) || (!was_down && (clicked || down));
        if self.close.swap(false, Relaxed) {
            self.overlay.store(false, Relaxed);
            if host.mod_screen() == Some(ID) { host.mod_screen_close(ID); }
            return;
        }
        if !pressed { return; }
        if host.mod_screen() == Some(ID) {
            host.mod_screen_close(ID);
        } else if host.playing() {
            self.reset_input();
            self.refused.store(!host.mod_screen_open(ID), Relaxed);
        }
    }

    fn screen_closing(&self, _: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        if event.screen.id == "paused" { self.overlay.store(false, Relaxed); }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if event.screen.id == "paused" && !self.overlay.load(Relaxed) {
            let d = &mut *event.draw;
            d.fill(PAUSE_BUTTON, GLASS_TOP);
            d.fill([6.0, 24.0, 86.0, 2.0], ORANGE);
            ctext(d, "LunaVisuals", 49.0, 12.0, TEXT);
            return;
        }
        if !self.visible(host, event.screen.id) { return; }
        let d: &mut dyn DrawContext = &mut *event.draw;
        let Ok(mut ui) = self.ui.lock() else { return };
        ui.size = d.size();
        self.draw_menu(host, d, &ui);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        if event.screen.id == "paused" && !self.overlay.load(Relaxed)
            && event.button == 0 && inside(event.screen.mouse, PAUSE_BUTTON) {
            self.reset_input();
            self.overlay.store(true, Relaxed);
            self.refused.store(false, Relaxed);
            return Flow::Cancel;
        }
        if !self.visible(host, event.screen.id) { return Flow::Continue; }
        let m = event.screen.mouse;
        if event.button != 0 { return Flow::Cancel; }
        let Ok(mut ui) = self.ui.lock() else { return Flow::Cancel };
        ui.press = true;
        ui.moved = 0.0;
        ui.slider = None;
        // pressing a slider row starts a slider drag at once
        let p = panel(ui.size);
        let (top, bot) = content(p);
        if m[1] >= top && m[1] <= bot {
            for (i, row) in rows(ui.tab).iter().enumerate() {
                let r = row_rect(p, i, ui.scroll);
                if let Kind::Slider(_, set) = &row.kind {
                    if inside(m, r) { set(&self.state, slider_value(r, m[0])); ui.slider = Some(i); }
                }
            }
        }
        Flow::Cancel
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        if !self.visible(host, event.screen.id) { return Flow::Continue; }
        let (m, dx, dy) = (event.screen.mouse, event.delta[0] as f32, event.delta[1] as f32);
        let Ok(mut ui) = self.ui.lock() else { return Flow::Cancel };
        ui.moved += dx.abs() + dy.abs();
        let p = panel(ui.size);
        if let Some(i) = ui.slider {
            if let Some(Row { kind: Kind::Slider(_, set), .. }) = rows(ui.tab).get(i) {
                set(&self.state, slider_value(row_rect(p, i, ui.scroll), m[0]));
            }
        } else {
            let max = max_scroll(p, rows(ui.tab).len());
            ui.scroll = (ui.scroll - dy).clamp(0.0, max);
        }
        Flow::Cancel
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        if !self.visible(host, event.screen.id) { return Flow::Continue; }
        let m = event.screen.mouse;
        if event.button != 0 { return Flow::Cancel; }
        let Ok(mut ui) = self.ui.lock() else { return Flow::Cancel };
        let was_slider = ui.slider.take().is_some();
        if !was_slider && ui.press && ui.moved < 4.0 { self.tap(&mut ui, m); }
        ui.press = false;
        Flow::Cancel
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if !self.visible(host, event.screen.id) { return Flow::Continue; }
        let dy = event.scroll[1] as f32;
        let Ok(mut ui) = self.ui.lock() else { return Flow::Cancel };
        let max = max_scroll(panel(ui.size), rows(ui.tab).len());
        ui.scroll = (ui.scroll - dy * 12.0).clamp(0.0, max);
        Flow::Cancel
    }

    /// CustomFog: blend the computed fog colour toward LunaVisuals orange.
    fn compute_fog_color(&self, _: &dyn ClientHost, event: &mut ComputeFogColorEvent<'_>) {
        if !self.state.fog_on.load(Relaxed) { return; }
        let k = self.state.fog();
        let target = [1.0_f32, 0.42, 0.0];
        for i in 0..3 { event.rgb[i] += (target[i] - event.rgb[i]) * k; }
    }

    /// PlayerGlow: orange outline on players (other entities keep vanilla's answer).
    fn entity_outline(&self, _: &dyn ClientHost, event: &mut EntityOutlineEvent<'_>) {
        if self.state.glow.load(Relaxed) && event.kind == "minecraft:player" { *event.outline = Some(0x00FF_6B00); }
    }

    /// Watermark: glass pill with orange glow edge, crescent logo and name.
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if self.refused.load(Relaxed) {
            event.draw.text("Menu blocked - use Pause > LunaVisuals", [6.0, 78.0], AMBER, true);
        }
        if !self.state.watermark.load(Relaxed) { return; }
        let d = &mut *event.draw;
        let key_hint = pretty_key(&menu_key(host));
        let (x, y, label) = (6.0_f32, 44.0_f32, "LunaVisuals");
        let (w, h) = (d.text_width(label) + 30.0, 18.0_f32);
        for i in (1..=3).rev() {
            let e = i as f32;
            d.fill([x - e, y - e, w + 2.0 * e, h + 2.0 * e], (((0x14 * (4 - i)) as u32) << 24) | 0x00FF_6B00);
        }
        d.fill_gradient([x, y, w, h], GLASS_TOP, GLASS_BOT);
        d.fill([x, y + h - 1.0, w, 1.0], ORANGE);
        crescent(d, x + 10.0, y + h * 0.5, 6.0, AMBER);
        d.text(label, [x + 22.0, y + 5.0], TEXT, true);
        d.text_scaled(&format!("menu: {key_hint} / Pause"), [x + 2.0, y + h + 3.0], 0.7, AMBER, true);
    }
}
