//! 游戏客户区、窗口尺寸均为物理像素；只把用户拖动的偏移换算到 1080p 保存。
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::snap::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Stage {
    Menu,
    MenuLeft,
    MenuBelow,
    Briefing,
    BriefingRight,
    Battle,
    Result,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Dock {
    stage: Stage,
    pub(super) viewport: Rect,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Docks(BTreeMap<Stage, Offset>);

// 游戏内沿用旧版 [dx, dy]；副屏位置相对工作区，独立于游戏分辨率。
#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum Offset {
    Game(f64, f64),
    Screen { monitor: String, x: i32, y: i32 },
}

impl Dock {
    pub fn valid(&self) -> bool {
        let v = self.viewport;
        v.width > 0
            && v.height > 0
            && v.x.checked_add(v.width).is_some()
            && v.y.checked_add(v.height).is_some()
    }

    fn scale(self) -> f64 {
        f64::from(self.viewport.height) / 1080.0
    }

    fn origin(self, width: i32, height: i32, tooltip_top: i32) -> (f64, f64) {
        let s = self.scale();
        let w = f64::from(self.viewport.width);
        let frame = w.min(1920.0 * s);
        let left = (w - frame) / 2.0;
        let (x, y) = match self.stage {
            // Leave the top-center lobby controls, bottom-left social links and bottom-right SID clear.
            Stage::Menu => (
                w - 40.0 * s - f64::from(width),
                1024.0 * s - f64::from(height),
            ),
            Stage::MenuLeft => (224.0 * s, 1024.0 * s - f64::from(height)),
            Stage::MenuBelow => (
                (w - f64::from(width)) / 2.0,
                152.0 * s - f64::from(tooltip_top),
            ),
            Stage::BriefingRight => (
                w - left - 120.0 * s - f64::from(width),
                16.0 * s - f64::from(tooltip_top),
            ),
            Stage::Briefing => (left + 120.0 * s, 16.0 * s - f64::from(tooltip_top)),
            // 窄屏或放大后超出原版计分栏右侧留白，移到菜单下方。
            Stage::Battle
                if w < 1.75 * f64::from(self.viewport.height) || f64::from(width) > 312.0 * s =>
            {
                (
                    w - 16.0 * s - f64::from(width),
                    112.0 * s - f64::from(tooltip_top),
                )
            }
            Stage::Battle => (
                left + 1620.0 * s - f64::from(width),
                8.0 * s - f64::from(tooltip_top),
            ),
            // 结算向上展开，窗口高度已包含顶部提示区域。
            Stage::Result => (
                left + frame - 60.0 * s - f64::from(width),
                1064.0 * s - f64::from(height),
            ),
        };
        (
            f64::from(self.viewport.x) + x,
            f64::from(self.viewport.y) + y,
        )
    }
}

impl Docks {
    pub fn drag_to_screen(&mut self, dock: Dock, rect: Rect, monitor: String, area: Rect) {
        self.0.insert(
            dock.stage,
            Offset::Screen {
                monitor,
                x: rect.x - area.x,
                y: rect.y - area.y,
            },
        );
    }

    pub fn bounds_on(
        &self,
        dock: Dock,
        width: i32,
        height: i32,
        tooltip: (i32, i32),
        work_area: impl FnOnce(&str) -> Option<Rect>,
    ) -> Rect {
        if let Some(Offset::Screen { monitor, x, y }) = self.0.get(&dock.stage)
            && let Some(area) = work_area(monitor)
        {
            let width = width.clamp(1, area.width);
            let height = height.clamp(1, area.height);
            return Rect {
                x: area.x + (*x).clamp(0, area.width - width),
                y: area.y + y.saturating_sub(tooltip.0).clamp(0, area.height - height),
                width,
                height,
            };
        }
        self.bounds(dock, width, height, tooltip)
    }

    pub fn bounds(
        &self,
        dock: Dock,
        width: i32,
        height: i32,
        (tooltip_top, tooltip_bottom): (i32, i32),
    ) -> Rect {
        let v = dock.viewport;
        let width = width.clamp(1, v.width);
        let height = height.clamp(1, v.height);
        let (x, y) = dock.origin(width, height - tooltip_bottom.clamp(0, height), tooltip_top);
        let (dx, dy) = match self.0.get(&dock.stage) {
            Some(Offset::Game(x, y)) => (*x, *y),
            _ => (0., 0.),
        };
        Rect {
            x: ((x + dx * dock.scale()).round() as i32).clamp(v.x, v.x + v.width - width),
            y: ((y + dy * dock.scale()).round() as i32).clamp(v.y, v.y + v.height - height),
            width,
            height,
        }
    }

    pub fn drag(&mut self, dock: Dock, rect: Rect) {
        let (x, y) = dock.origin(rect.width, rect.height, 0);
        let v = dock.viewport;
        let dx = f64::from(rect.x.clamp(v.x, v.x + (v.width - rect.width).max(0))) - x;
        let dy = f64::from(rect.y.clamp(v.y, v.y + (v.height - rect.height).max(0))) - y;
        self.0.insert(
            dock.stage,
            Offset::Game(dx / dock.scale(), dy / dock.scale()),
        );
    }

    pub fn reset(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Stage::*;

    const HD: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    fn dock(stage: Stage) -> Dock {
        Dock {
            stage,
            viewport: HD,
        }
    }

    fn at(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn alternative_anchors_have_independent_drag_offsets() {
        let mut docks = Docks::default();
        let parse = |stage: &str| -> Dock {
            serde_json::from_value(serde_json::json!({
                "stage": stage, "viewport": HD
            }))
            .expect("valid placement")
        };
        let right = parse("briefingRight");
        assert_eq!(
            docks.bounds(right, 456, 200, (0, 0)),
            at(1344, 16, 456, 200)
        );
        docks.drag(right, at(1300, 36, 456, 200));
        assert_eq!(
            docks.bounds(dock(Briefing), 456, 200, (0, 0)),
            at(120, 16, 456, 200)
        );
        assert_eq!(
            docks.bounds(right, 456, 200, (0, 0)),
            at(1300, 36, 456, 200)
        );
        assert_eq!(
            docks.bounds(parse("menuLeft"), 320, 40, (0, 0)),
            at(224, 984, 320, 40)
        );
        assert_eq!(
            docks.bounds(parse("menuBelow"), 320, 40, (0, 0)),
            at(800, 152, 320, 40)
        );
    }

    #[test]
    fn menu_clears_lobby_header_and_keeps_its_own_offset() {
        let mut docks = Docks::default();
        assert_eq!(
            docks.bounds(dock(Menu), 320, 40, (0, 0)),
            at(1560, 984, 320, 40)
        );
        docks.drag(dock(Menu), at(1580, 1002, 320, 40));
        let large = Dock {
            stage: Menu,
            viewport: at(-3840, 0, 3840, 2160),
        };
        assert_eq!(
            docks.bounds(large, 640, 80, (0, 0)),
            at(-680, 2004, 640, 80)
        );
        assert_eq!(
            docks.bounds(dock(Battle), 296, 68, (0, 0)),
            at(1324, 8, 296, 68)
        );
    }

    #[test]
    fn resize_keeps_the_stage_corner_and_accounts_for_tooltip_space() {
        let docks = Docks::default();
        assert_eq!(
            docks.bounds(dock(Briefing), 456, 360, (0, 0)),
            at(120, 16, 456, 360)
        );
        assert_eq!(
            docks.bounds(dock(Battle), 296, 68, (0, 0)),
            at(1324, 8, 296, 68)
        );
        assert_eq!(
            docks.bounds(dock(Battle), 500, 200, (8, 0)),
            at(1404, 104, 500, 200)
        );
        assert_eq!(
            docks.bounds(dock(Result), 300, 90, (0, 0)),
            at(1560, 974, 300, 90)
        );
        assert_eq!(
            docks.bounds(dock(Result), 480, 450, (80, 0)),
            at(1380, 614, 480, 450)
        );
    }

    #[test]
    fn bottom_tooltip_keeps_dragged_result_panel_in_place() {
        let mut docks = Docks::default();
        docks.drag(dock(Result), at(930, 300, 360, 220));
        assert_eq!(
            docks.bounds(dock(Result), 360, 350, (0, 130)),
            at(930, 300, 360, 350)
        );
        assert_eq!(
            docks.bounds(dock(Result), 360, 350, (130, 0)),
            at(930, 170, 360, 350)
        );
        assert_eq!(
            docks.bounds(dock(Result), 360, 220, (0, 0)),
            at(930, 300, 360, 220)
        );
    }

    #[test]
    fn narrow_briefing_and_result_keep_game_height_scaled_margins() {
        let viewport = at(80, 100, 1440, 1080);
        let docks = Docks::default();
        assert_eq!(
            docks.bounds(
                Dock {
                    stage: Briefing,
                    viewport
                },
                456,
                360,
                (0, 0)
            ),
            at(200, 116, 456, 360)
        );
        assert_eq!(
            docks.bounds(
                Dock {
                    stage: Result,
                    viewport
                },
                360,
                100,
                (0, 0)
            ),
            at(1100, 1064, 360, 100)
        );
    }
    #[test]
    fn ultrawide_centers_a_16_9_frame_even_on_negative_monitors() {
        let dock: Dock = serde_json::from_str(
            r#"{"stage":"briefing","viewport":{"x":-5120,"y":-240,"width":5120,"height":2160}}"#,
        )
        .expect("dock");
        assert_eq!(
            Docks::default().bounds(dock, 912, 720, (0, 0)),
            at(-4240, -208, 912, 720)
        );
    }

    #[test]
    fn narrow_battle_avoids_menu_and_oversized_panel_stays_inside_client() {
        let narrow = Dock {
            stage: Battle,
            viewport: at(80, 100, 1440, 1080),
        };
        let docks = Docks::default();
        assert_eq!(
            docks.bounds(narrow, 296, 80, (0, 0)),
            at(1208, 212, 296, 80)
        );
        assert_eq!(docks.bounds(narrow, 1600, 1200, (0, 0)), narrow.viewport);
    }

    #[test]
    fn drags_scale_per_stage_and_reset_clears_all_saved_offsets() {
        let mut docks = Docks::default();
        docks.drag(dock(Battle), at(1224, 58, 296, 68));
        docks.drag(dock(Result), at(1450, 900, 300, 90));
        let mut loaded: Docks =
            serde_json::from_str(&serde_json::to_string(&docks).expect("save")).expect("load");
        let large = Dock {
            stage: Battle,
            viewport: at(-3840, 40, 3840, 2160),
        };
        assert_eq!(
            loaded.bounds(large, 592, 136, (0, 0)),
            at(-1392, 156, 592, 136)
        );
        assert_eq!(
            loaded.bounds(dock(Result), 480, 300, (0, 0)),
            at(1270, 690, 480, 300)
        );
        assert_eq!(
            loaded.bounds(dock(Briefing), 456, 360, (0, 0)),
            at(120, 16, 456, 360)
        );
        loaded.reset();
        assert_eq!(
            loaded.bounds(dock(Battle), 296, 68, (0, 0)),
            at(1324, 8, 296, 68)
        );
        assert_eq!(
            loaded.bounds(dock(Result), 300, 90, (0, 0)),
            at(1560, 974, 300, 90)
        );
    }

    #[test]
    fn enlarged_battle_strip_moves_below_menu_instead_of_covering_the_score() {
        assert_eq!(
            Docks::default().bounds(dock(Battle), 385, 108, (0, 0)),
            at(1519, 112, 385, 108)
        );
    }

    #[test]
    fn drag_to_secondary_survives_layout_and_restart() {
        let mut docks = Docks::default();
        let rect = at(-1200, 900, 320, 40);
        let area = at(-3440, 717, 3440, 1440);
        docks.drag_to_screen(dock(Menu), rect, "left".into(), area);
        let saved = serde_json::to_string(&docks).expect("保存副屏位置");
        let loaded: Docks = serde_json::from_str(&saved).expect("恢复副屏位置");
        let screen = |name: &str| (name == "left").then_some(area);
        assert_eq!(loaded.bounds_on(dock(Menu), 320, 40, (0, 0), screen), rect);
        assert_eq!(
            loaded.bounds_on(dock(Menu), 320, 90, (50, 0), screen),
            at(-1200, 850, 320, 90)
        );
        assert_eq!(
            loaded.bounds_on(dock(Menu), 320, 40, (0, 0), |_| None),
            at(1560, 984, 320, 40)
        );
    }

    #[test]
    fn dragging_outside_stops_at_game_edges() {
        let mut docks = Docks::default();
        docks.drag(dock(Briefing), at(-500, 1111, 456, 360));
        assert_eq!(
            docks.bounds(dock(Briefing), 456, 360, (0, 0)),
            at(0, 720, 456, 360)
        );
    }
}
