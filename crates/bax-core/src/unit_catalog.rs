//! 随 BAX 打包的 BA-Units 单位目录。
use crate::report::{UnitAppearance, UnitClass, UnitKind};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::LazyLock,
};

#[derive(Debug, Deserialize)]
struct Appearance(Option<String>, usize);

#[derive(Debug, Deserialize)]
struct Upgrade {
    owner: i64,
    group: i64,
    order: i64,
    cost: i64,
    replacement: i64,
    name: Option<String>,
    suffix: Option<String>,
    caption: String,
    thumbnail: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Specialization {
    pub country: u32,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct Catalog {
    pub version: String,
    pub units: HashMap<i64, UnitKind>,
    appearances: HashMap<i64, Appearance>,
    options: HashMap<i64, Upgrade>,
    pub specializations: BTreeMap<u32, Specialization>,
    pub unit_specs: HashMap<i64, Vec<u32>>,
    unit_countries: HashMap<i64, UnitCountry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitCountry {
    Us,
    Ru,
}

impl<'de> Deserialize<'de> for UnitCountry {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u32::deserialize(deserializer)? {
            1 => Ok(Self::Ru),
            2 => Ok(Self::Us),
            id => Err(serde::de::Error::custom(format!(
                "unknown unit country {id}"
            ))),
        }
    }
}

const SOURCES: [&str; 6] = [
    include_str!("unit-catalog/1.1.0.2.json"),
    include_str!("unit-catalog/1.1.1.1.json"),
    include_str!("unit-catalog/1.2.0.3.json"),
    include_str!("unit-catalog/1.2.2.1.json"),
    include_str!("unit-catalog/1.3.0.json"),
    include_str!("unit-catalog/1.5.0.1.json"),
];

static CATALOGS: LazyLock<[Catalog; SOURCES.len()]> =
    LazyLock::new(|| SOURCES.map(|raw| serde_json::from_str(raw).expect("内置 BA-Units 目录")));

// 版本未知时仍可辨认旧版才有的单位。只保留各目录共有的兵种含义。
static METADATA: LazyLock<HashMap<i64, UnitKind>> = LazyLock::new(|| {
    let mut units = HashMap::<i64, UnitKind>::new();
    for catalog in &*CATALOGS {
        for (&id, next) in &catalog.units {
            let unit = units.entry(id).or_insert_with(|| UnitKind {
                base_cost: None,
                ..next.clone()
            });
            if next.name.is_some() {
                unit.name.clone_from(&next.name);
            }
            if UnitClass::of(unit.category, unit.role) != UnitClass::of(next.category, next.role) {
                unit.category = None;
                unit.role = None;
            }
        }
    }
    units
});

pub fn latest() -> &'static Catalog {
    &CATALOGS[CATALOGS.len() - 1]
}

pub fn all() -> &'static [Catalog] {
    &*CATALOGS
}

pub fn exact(version: Option<&str>) -> Option<&'static Catalog> {
    let version = version?;
    CATALOGS.iter().find(|catalog| catalog.version == version)
}

pub fn kinds(version: Option<&str>) -> &'static HashMap<i64, UnitKind> {
    exact(version).map_or(&*METADATA, |catalog| &catalog.units)
}

/// With no exact catalog, only use countries that agree across catalogs containing the model.
pub fn country(version: Option<&str>, id: i64) -> Option<UnitCountry> {
    if let Some(catalog) = exact(version) {
        return catalog.unit_countries.get(&id).copied();
    }
    let mut entries = all()
        .iter()
        .filter(|catalog| catalog.units.contains_key(&id))
        .map(|catalog| catalog.unit_countries.get(&id).copied());
    let first = entries.next()??;
    entries.all(|entry| entry == Some(first)).then_some(first)
}

/// 版本未知时与配装详情共用选项判定，配置有歧义时显示基础单位。
pub fn appearance(version: Option<&str>, id: i64, options: &[i64]) -> Option<UnitAppearance> {
    if let Some(catalog) = exact(version) {
        return catalog.appearance(id, options);
    }
    if !options.is_empty() {
        let candidates = CATALOGS
            .iter()
            .rev()
            .filter(|catalog| {
                options.iter().all(|key| {
                    catalog
                        .options
                        .get(key)
                        .is_some_and(|option| option.owner == id)
                })
            })
            .filter_map(|catalog| catalog.appearance(id, options));
        if let Some(kit) = consistent_appearance(candidates) {
            return Some(kit);
        }
    }
    CATALOGS
        .iter()
        .rev()
        .find_map(|catalog| catalog.appearance(id, &[]))
}

/// Resolve recorded choices without treating missing or invalid options as a stock loadout.
pub fn configured_appearance(
    version: Option<&str>,
    model: i64,
    options: Option<&[i64]>,
) -> Option<UnitAppearance> {
    LoadoutCatalogs::for_report(version, std::iter::empty()).appearance(model, options)
}

/// 仅缩小展示用目录范围。定价、统计和其他版本相关逻辑仍使用原始版本。
#[derive(Debug)]
pub struct LoadoutCatalogs(Vec<&'static Catalog>);

impl LoadoutCatalogs {
    pub fn for_report<'a>(
        version: Option<&str>,
        units: impl Iterator<Item = (i64, &'a [i64])>,
    ) -> Self {
        if let Some(catalog) = exact(version) {
            return Self(vec![catalog]);
        }
        let mut candidates: Vec<_> = all().iter().rev().collect();
        for (model, options) in units {
            candidates.retain(|c| {
                c.units.contains_key(&model)
                    && options
                        .iter()
                        .all(|id| c.options.get(id).is_some_and(|o| o.owner == model))
            });
            if candidates.is_empty() {
                // 未收录的新单位不应影响其他单位原有的逐条识别。
                return Self(all().iter().rev().collect());
            }
        }
        Self(candidates)
    }

    pub fn appearance(&self, model: i64, options: Option<&[i64]>) -> Option<UnitAppearance> {
        let selected = options.unwrap_or_default();
        let resolve = |catalog: &Catalog| {
            let group_count = catalog.appearances.get(&model)?.1;
            if selected.is_empty() && group_count != 0 {
                return None;
            }
            let mut groups = BTreeSet::new();
            for id in selected {
                let option = catalog.options.get(id)?;
                if option.owner != model || !groups.insert(option.group) {
                    return None;
                }
            }
            catalog.appearance(model, selected)
        };
        consistent_appearance(self.0.iter().filter_map(|c| resolve(c)))
    }
}

// 目录按新到旧排列。选项说明一致时允许新版修正名称、后缀或图标。
fn consistent_appearance(
    mut appearances: impl Iterator<Item = UnitAppearance>,
) -> Option<UnitAppearance> {
    let first = appearances.next()?;
    appearances
        .all(|value| value.configuration == first.configuration)
        .then_some(first)
}

/// Whether a tracked aircraft actually deployed with its nuclear armament.
/// None means the relevant weapon slot could not be established.
pub fn nuclear_aircraft_loadout(
    version: Option<&str>,
    model: i64,
    options: Option<&[i64]>,
) -> Option<bool> {
    let nuclear_option = match model {
        293 => 1026,                                                       // B-1B Lancer
        299 => 1083,                                                       // B-2 Spirit
        317 => 1740,                                                       // Tu-160
        702 => return kinds(version).contains_key(&model).then_some(true), // MiG-31K (S)
        _ => return Some(false),
    };
    let selected = options?;
    let resolve = |catalog: &Catalog| {
        let slot = catalog.options.get(&nuclear_option)?;
        let mut choices = selected.iter().copied().filter(|id| {
            catalog
                .options
                .get(id)
                .is_some_and(|option| option.owner == model && option.group == slot.group)
        });
        let choice = choices.next()?;
        choices
            .all(|id| id == choice)
            .then_some(choice == nuclear_option)
    };
    if let Some(catalog) = exact(version) {
        return resolve(catalog);
    }
    let mut resolved = all().iter().filter_map(resolve);
    let first = resolved.next()?;
    resolved.all(|value| value == first).then_some(first)
}

impl Catalog {
    pub fn option_caption(&self, model: i64, id: i64) -> Option<&str> {
        let option = self.options.get(&id)?;
        (option.owner == model).then_some(option.caption.as_str())
    }

    /// 只有选项列表覆盖所有改装组时才能算出实例的目录价格。
    pub fn price(&self, id: i64, options: &[i64]) -> Option<i64> {
        let mut cost = self.units.get(&id)?.base_cost?;
        let mut groups = BTreeSet::new();
        let mut replacement = false;
        for id_option in options {
            let option = self.options.get(id_option)?;
            if option.owner != id || !groups.insert(option.group) {
                return None;
            }
            if option.replacement != 0 && std::mem::replace(&mut replacement, true) {
                return None;
            }
            cost = cost.checked_add(option.cost)?;
        }
        (groups.len() == self.appearances.get(&id)?.1 && cost >= 0).then_some(cost)
    }

    fn appearance(&self, id: i64, option_ids: &[i64]) -> Option<UnitAppearance> {
        let base = self.units.get(&id)?;
        let mut chosen: Vec<_> = option_ids
            .iter()
            .filter_map(|id| self.options.get(id).map(|option| (*id, option)))
            .filter(|(_, option)| option.owner == id)
            .collect();
        chosen.sort_by_key(|(id, option)| (option.order, option.group, *id));
        chosen.dedup_by_key(|(id, _)| *id);
        let effective_id = chosen
            .iter()
            .rev()
            .map(|(_, option)| option.replacement)
            .find(|id| self.units.contains_key(id))
            .unwrap_or(id);
        let mut name = self.units[&effective_id]
            .name
            .clone()
            .or_else(|| base.name.clone())?;
        let mut thumbnail = self.appearances.get(&effective_id)?.0.clone();
        let mut configuration = Vec::with_capacity(chosen.len());
        // T-72AV 的 V 只修饰原车型，Object 787 仍保留装甲配置说明。
        let object_787 = id == 615 && chosen.iter().any(|(key, _)| *key == 3033);
        for (key, option) in chosen {
            if let Some(replacement) = option.name.as_ref().filter(|s| !s.is_empty()) {
                name.clone_from(replacement);
            } else if let Some(suffix) = &option.suffix
                && !(object_787 && key == 3035)
            {
                name.push_str(suffix);
            }
            if option.thumbnail.is_some() {
                thumbnail.clone_from(&option.thumbnail);
            }
            configuration.push(option.caption.clone());
        }
        Some(UnitAppearance {
            name,
            thumbnail,
            configuration,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_preserves_conversions_and_scopes_the_t72_suffix() {
        for version in [
            None,
            Some("1.5.0.1"),
            Some("1.3.0.1"),
            Some("1.3.0"),
            Some("1.2.2.1"),
        ] {
            for armor in [3034, 3035] {
                let kit = appearance(version, 615, &[armor, 3033]).expect("Object 787");
                assert_eq!(
                    Some(&kit),
                    appearance(version, 615, &[3033, armor, armor]).as_ref()
                );
                assert_eq!(kit.name, "Gadyuka Object 787");
                assert_eq!(
                    kit.thumbnail.as_deref(),
                    Some("DLC3_BMPT_GADUKA-Label.webp")
                );
                assert_eq!(kit.configuration.len(), 2);
            }
            assert_eq!(
                appearance(version, 615, &[3032, 3035])
                    .expect("T-72AV")
                    .name,
                "T-72AV"
            );
        }
    }

    #[test]
    fn report_keeps_newer_icons_when_option_captions_agree() {
        assert_eq!(
            appearance(None, 293, &[1026])
                .and_then(|a| a.thumbnail)
                .as_deref(),
            Some("US_B1_NUKE-Label.webp")
        );
        assert!(
            appearance(None, 233, &[548])
                .expect("base")
                .configuration
                .is_empty()
        );
    }

    #[test]
    fn configuration_survives_name_changes_but_not_conflicting_choices() {
        let kit =
            configured_appearance(None, 615, Some(&[3033, 3035])).expect("configured appearance");
        assert_eq!(kit.configuration.len(), 2);
        assert!(configured_appearance(None, 233, Some(&[548])).is_none());
        assert!(configured_appearance(None, 233, None).is_none());
        assert!(configured_appearance(None, 233, Some(&[3035])).is_none());
        assert_eq!(
            configured_appearance(Some("1.1.0.2"), 233, Some(&[548]))
                .expect("catalog configuration")
                .name,
            "96K6 Pantsir-S1"
        );
    }

    #[test]
    fn tracked_nuclear_aircraft_require_the_actual_weapon_slot() {
        let version = Some("1.3.0");
        for (model, nuclear, conventional) in
            [(293, 1026, 1024), (299, 1083, 1082), (317, 1740, 1398)]
        {
            assert_eq!(
                nuclear_aircraft_loadout(version, model, Some(&[nuclear])),
                Some(true)
            );
            assert_eq!(
                nuclear_aircraft_loadout(None, model, Some(&[conventional])),
                Some(false)
            );
            assert_eq!(
                nuclear_aircraft_loadout(version, model, Some(&[nuclear, conventional])),
                None
            );
            assert_eq!(nuclear_aircraft_loadout(version, model, None), None);
        }
        assert_eq!(nuclear_aircraft_loadout(version, 702, None), Some(true));
        assert_eq!(nuclear_aircraft_loadout(Some("1.1.0.2"), 702, None), None);
        assert_eq!(
            configured_appearance(None, 293, Some(&[1026]))
                .and_then(|appearance| appearance.thumbnail)
                .as_deref(),
            Some("US_B1_NUKE-Label.webp")
        );
    }

    #[test]
    fn a_matched_version_resolves_explicit_option_names_and_thumbnails() {
        let version = Some("1.2.2.1");
        assert_eq!(appearance(version, 3, &[]).expect("基础单位").name, "BMP-3");
        assert_eq!(
            appearance(version, 3, &[470, 470]).expect("改装单位").name,
            "BMP-3M"
        );
        let epokha = appearance(version, 3, &[471]).expect("改装单位");
        assert_eq!(epokha.name, "BMP-3M Epokha");
        assert!(epokha.configuration[0].contains("Epokha"));
        assert_eq!(
            epokha.thumbnail.as_deref(),
            Some("RU_BMP3_EPOKHA-Label.webp")
        );
        assert_eq!(
            appearance(version, 3, &[413, 999_999])
                .expect("基础单位")
                .name,
            "BMP-3"
        );
        assert!(appearance(version, 999_999, &[470]).is_none());
    }

    #[test]
    fn an_unversioned_appearance_keeps_consistent_names_but_no_costs() {
        assert_eq!(
            appearance(None, 3, &[470])
                .expect("各目录一致的改装单位")
                .name,
            "BMP-3M"
        );
        assert_eq!(
            appearance(None, 3, &[999_999]).expect("基础单位").name,
            "BMP-3"
        );
        assert!(kinds(None)[&3].base_cost.is_none());
        assert!(exact(Some("1.2.2")).is_none());
    }

    #[test]
    fn option_order_does_not_change_the_label() {
        let catalog = latest();
        for &unit in catalog.units.keys() {
            let ids: Vec<_> = catalog
                .options
                .iter()
                .filter_map(|(&id, option)| (option.owner == unit).then_some(id))
                .collect();
            let reversed: Vec<_> = ids.iter().rev().copied().collect();
            assert_eq!(
                catalog.appearance(unit, &ids),
                catalog.appearance(unit, &reversed)
            );
        }
    }
}
