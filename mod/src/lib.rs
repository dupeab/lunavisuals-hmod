//! LunaVisuals for Starling / Horizon (Minecraft Java 26.3 in Rust) - native mod, first slice.
//!
//! Only APIs that appear in Horizon's own modding book are used here:
//!   * `gui_render_post`  -> DrawContext::{fill, fill_gradient, text, text_width, size}  (HUD)
//!   * `sky_environment`  -> SkyEnvironmentEvent { day_time, rain, thunder }             (TimeChanger / Weather)
//!   * `compute_cloud_color` -> ComputeCloudColorEvent { color }                         (orange clouds)
//! Everything is client-side and visual only: the server's clock and weather are untouched.
use mod_api::{self, ClientHost, ComputeCloudColorEvent, GuiRenderPostEvent, Hooks, SkyEnvironmentEvent};

// ---- LunaVisuals palette (0xAARRGGBB) ----
const ORANGE: u32 = 0xFFFF_6B00; // #FF6B00
const AMBER: u32 = 0xFFFF_9E00; // #FF9E00
const GLASS_TOP: u32 = 0xB016_1618; // #161618, translucent
const GLASS_BOT: u32 = 0xC00D_0D0D; // #0D0D0D, translucent
const TEXT: u32 = 0xFFF0_F0F2;

// ---- Settings (compile-time for now; an in-game settings screen is the next step) ----
const TIME_OF_DAY: Option<i64> = Some(6000); // None = vanilla. 0 sunrise, 6000 noon, 12000 sunset, 18000 midnight
const CLEAR_WEATHER: bool = true;
const TINT_CLOUDS: bool = true;
const SHOW_WATERMARK: bool = true;

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// TimeChanger + weather control: the sun, sky colour, stars, clouds and rain follow.
    fn sky_environment(&self, _: &dyn ClientHost, event: &mut SkyEnvironmentEvent) {
        if let Some(t) = TIME_OF_DAY {
            let day = i128::from(event.day_time).div_euclid(24000) * 24000 + i128::from(t);
            event.day_time = i64::try_from(day).unwrap_or(event.day_time);
        }
        if CLEAR_WEATHER {
            event.rain = 0.0;
            event.thunder = 0.0;
        }
    }

    /// Warm orange clouds; alpha keeps the dimension's own cloud visibility.
    fn compute_cloud_color(&self, _: &dyn ClientHost, event: &mut ComputeCloudColorEvent<'_>) {
        if TINT_CLOUDS {
            *event.color = [1.0, 0.55, 0.12, event.color[3]];
        }
    }

    /// Watermark: glass pill with an orange glow edge, a crescent-moon logo and the name.
    fn gui_render_post(&self, _: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        if !SHOW_WATERMARK || event.gui_hidden {
            return;
        }
        let (x, y) = (6.0_f32, 6.0_f32);
        let label = "LunaVisuals";
        let text_w = event.batch.text_width(label);
        let (w, h) = (text_w + 30.0, 18.0_f32);

        // glow: three faint rings around the pill, then the glass body, then an accent line
        for i in (1..=3).rev() {
            let e = i as f32;
            let a = (0x14 * (4 - i)) as u32;
            event.batch.fill([x - e, y - e, w + 2.0 * e, h + 2.0 * e], (a << 24) | 0x00FF_6B00);
        }
        event.batch.fill_gradient([x, y, w, h], GLASS_TOP, GLASS_BOT);
        event.batch.fill([x, y + h - 1.0, w, 1.0], ORANGE);

        // crescent logo = outer disc minus an offset inner disc, scanned row by row
        let (cx, cy, r) = (x + 10.0, y + h * 0.5, 6.0_f32);
        let (ox, ri) = (r * 0.45, r * 0.82);
        let mut dy = -r;
        while dy <= r {
            let outer = (r * r - dy * dy).max(0.0).sqrt();
            let mut right = outer;
            if dy.abs() < ri {
                right = right.min(ox - (ri * ri - dy * dy).sqrt()); // stop where the bite starts
            }
            if right > -outer {
                event.batch.fill([cx - outer, cy + dy, right + outer, 1.0], AMBER);
            }
            dy += 1.0;
        }

        event.batch.text(label, [x + 22.0, y + 5.0], TEXT, true);
    }
}
