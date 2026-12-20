//! LunaVisuals for Starling (Sunrise mod API, `.smod`) - native mod, first slice.
//!
//! Hooks used, as declared in sunrise-org/sunrise (crates/sunrise-mod-vocab/src/hooks):
//!   render_gui_post(draw)                     -> HUD watermark
//!   compute_fog_color(partial, camera, fog_type, rgb) -> orange fog tint (CustomFog)
//!   entity_outline(entity_id, kind, outline)  -> optional orange glow on players (off by default)
//! DrawContext methods used: fill, fill_gradient, text, text_width (host/draw.rs).
//! Visual only: nothing is sent to the server.
use mod_api::{self, ClientHost, ComputeFogColorEvent, EntityOutlineEvent, Hooks, RenderGuiPostEvent};

// ---- LunaVisuals palette (0xAARRGGBB) ----
const ORANGE: u32 = 0xFFFF_6B00; // #FF6B00
const AMBER: u32 = 0xFFFF_9E00; // #FF9E00
const GLASS_TOP: u32 = 0xB016_1618; // #161618, translucent
const GLASS_BOT: u32 = 0xC00D_0D0D; // #0D0D0D, translucent
const TEXT: u32 = 0xFFF0_F0F2;

// ---- Settings (compile-time for now) ----
const SHOW_WATERMARK: bool = true;
const FOG_TINT: f32 = 0.35; // 0 = vanilla fog, 1 = fully orange
const PLAYER_GLOW: bool = false; // wall-visible outline; leave off on servers that forbid it

#[derive(Default)]
struct Mod;

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    /// CustomFog: blend the computed fog colour toward LunaVisuals orange.
    fn compute_fog_color(&self, _: &dyn ClientHost, event: &mut ComputeFogColorEvent<'_>) {
        if FOG_TINT <= 0.0 {
            return;
        }
        let target = [1.0_f32, 0.42, 0.0];
        for i in 0..3 {
            event.rgb[i] += (target[i] - event.rgb[i]) * FOG_TINT;
        }
    }

    /// Orange glow outline on players (other entities keep vanilla's answer).
    fn entity_outline(&self, _: &dyn ClientHost, event: &mut EntityOutlineEvent<'_>) {
        if PLAYER_GLOW && event.kind == "minecraft:player" {
            *event.outline = Some(0x00FF_6B00);
        }
    }

    /// Watermark: glass pill with an orange glow edge, crescent-moon logo and name.
    fn render_gui_post(&self, _: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if !SHOW_WATERMARK {
            return;
        }
        let d = &mut *event.draw;
        let (x, y) = (6.0_f32, 6.0_f32);
        let label = "LunaVisuals";
        let (w, h) = (d.text_width(label) + 30.0, 18.0_f32);

        // glow rings, glass body, accent line
        for i in (1..=3).rev() {
            let e = i as f32;
            let a = (0x14 * (4 - i)) as u32;
            d.fill([x - e, y - e, w + 2.0 * e, h + 2.0 * e], (a << 24) | 0x00FF_6B00);
        }
        d.fill_gradient([x, y, w, h], GLASS_TOP, GLASS_BOT);
        d.fill([x, y + h - 1.0, w, 1.0], ORANGE);

        // crescent logo: outer disc minus an offset inner disc, scanned row by row
        let (cx, cy, r) = (x + 10.0, y + h * 0.5, 6.0_f32);
        let (ox, ri) = (r * 0.45, r * 0.82);
        let mut dy = -r;
        while dy <= r {
            let outer = (r * r - dy * dy).max(0.0).sqrt();
            let mut right = outer;
            if dy.abs() < ri {
                right = right.min(ox - (ri * ri - dy * dy).sqrt());
            }
            if right > -outer {
                d.fill([cx - outer, cy + dy, right + outer, 1.0], AMBER);
            }
            dy += 1.0;
        }
        d.text(label, [x + 22.0, y + 5.0], TEXT, true);
    }
}
