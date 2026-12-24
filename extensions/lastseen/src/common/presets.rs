// 移植自 lastseen-rs/crates/common/src/presets.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::common::config::{
    DetectorConfig, WarmBandConfig, default_hud_exclusions, default_warm_bands,
};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapPreset {
    pub id: String,
    pub label: String,
    pub description: String,
    pub detector: DetectorConfig,
}

pub fn builtin_presets() -> Vec<MapPreset> {
    let green_forest = DetectorConfig {
        preset_name: "green_forest_day".into(),
        min_dark_ratio: 0.21,
        ..Default::default()
    };
    let mut warm_no_yellow = DetectorConfig {
        preset_name: "warm_no_yellow".into(),
        ..Default::default()
    };
    for b in &mut warm_no_yellow.warm_bands {
        if b.name == "yellow" {
            b.enabled = false;
        }
    }
    let team_red = DetectorConfig {
        preset_name: "team_red_only".into(),
        warm_bands: vec![WarmBandConfig {
            name: "red_crimson".into(),
            enabled: true,
            ranges: vec![[0, 10], [162, 179]],
            min_s: 145,
            min_v: 90,
            display_rgb: [255, 76, 98],
        }],
        ..Default::default()
    };
    let mut dusk_low_light = DetectorConfig {
        preset_name: "dusk_low_light".into(),
        min_dark_ratio: 0.18,
        ..Default::default()
    };
    for b in &mut dusk_low_light.warm_bands {
        b.min_s = b.min_s.saturating_sub(15);
        b.min_v = b.min_v.saturating_sub(15);
    }
    let snow_high_contrast = DetectorConfig {
        preset_name: "snow_high_contrast".into(),
        min_dark_ratio: 0.23,
        hud_exclusions_norm: default_hud_exclusions(),
        warm_bands: default_warm_bands(),
        ..Default::default()
    };
    vec![
        MapPreset {
            id: "default_player_warm".into(),
            label: "默认暖色（通用多人）".into(),
            description: "红/洋红/橙琥珀/黄全暖色敌军带，兼容雪地与城市".into(),
            detector: DetectorConfig::default(),
        },
        MapPreset {
            id: "green_forest_day".into(),
            label: "绿林河流昼间".into(),
            description: "针对绿林/河流/远景粉占点图钉优化".into(),
            detector: green_forest,
        },
        MapPreset {
            id: "warm_no_yellow".into(),
            label: "暖色（排除黄色友军）".into(),
            description: "当我方队友分配为黄色时屏蔽黄色通道".into(),
            detector: warm_no_yellow,
        },
        MapPreset {
            id: "team_red_only".into(),
            label: "纯红队阵营色".into(),
            description: "仅检测红/猩红敌军阵营色".into(),
            detector: team_red,
        },
        MapPreset {
            id: "dusk_low_light".into(),
            label: "黄昏 / 夜间低光".into(),
            description: "适度放宽饱和度与亮度门限适应暗光地图".into(),
            detector: dusk_low_light,
        },
        MapPreset {
            id: "snow_high_contrast".into(),
            label: "雪地高反差".into(),
            description: "适配高亮度雪原背景与高饱和图标".into(),
            detector: snow_high_contrast,
        },
    ]
}
