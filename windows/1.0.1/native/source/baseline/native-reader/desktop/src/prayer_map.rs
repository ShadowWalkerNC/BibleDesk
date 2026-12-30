//! Coarse offline prayer cartography. No request text, geocoder, network or exact personal position.
use std::sync::OnceLock;
#[derive(Debug)]
pub(super) struct Country {
    pub code: &'static str,
    pub name: &'static str,
    pub continent: &'static str,
    pub subregion: &'static str,
    pub lon: f32,
    pub lat: f32,
    aliases: &'static str,
}
fn parse_countries() -> Vec<Country> {
    include_str!("atlas-countries.tsv")
        .lines()
        .map(|row| {
            let f: Vec<_> = row.split('\t').collect();
            assert_eq!(f.len(), 7);
            Country {
                code: f[0],
                name: f[1],
                continent: f[2],
                subregion: f[3],
                lon: f[4].parse().expect("map longitude"),
                lat: f[5].parse().expect("map latitude"),
                aliases: f[6],
            }
        })
        .collect()
}
pub(super) fn countries() -> &'static [Country] {
    static DATA: OnceLock<Vec<Country>> = OnceLock::new();
    DATA.get_or_init(parse_countries)
}
fn eq(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}
pub(super) fn country(label: &str) -> Option<&'static Country> {
    let label = label.trim();
    if label.is_empty() {
        return None;
    }
    let mut candidates = countries().iter().filter(|c| {
        eq(label, c.code)
            || eq(label, c.name)
            || c.aliases
                .split('|')
                .filter(|a| !a.is_empty())
                .any(|a| eq(label, a))
    });
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}
pub(super) fn regions() -> Vec<&'static str> {
    let mut r: Vec<_> = countries()
        .iter()
        .flat_map(|c| [c.continent, c.subregion])
        .collect();
    r.retain(|v| !v.is_empty() && *v != "Seven seas (open ocean)");
    r.sort_unstable();
    r.dedup();
    r
}
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Country(&'static str),
    Region(&'static str),
    Unplaced,
}
impl Filter {
    pub fn matches(&self, label: &str) -> bool {
        match self {
            Self::All => true,
            Self::Country(code) => country(label).is_some_and(|c| c.code == *code),
            Self::Region(region) => country(label).map_or_else(
                || eq(label, region),
                |c| c.continent == *region || c.subregion == *region,
            ),
            Self::Unplaced => country(label).is_none(),
        }
    }
    pub fn label(&self) -> &str {
        match self {
            Self::All => "All locations",
            Self::Country(code) => countries()
                .iter()
                .find(|c| c.code == *code)
                .map_or(code, |c| c.name),
            Self::Region(region) => region,
            Self::Unplaced => "Unplaced (no exact country)",
        }
    }
}
pub(super) fn totals<'a>(
    labels: impl IntoIterator<Item = &'a str>,
) -> (Vec<(&'static Country, usize)>, usize) {
    let mut counts = std::collections::BTreeMap::<&'static str, usize>::new();
    let mut unknown = 0;
    for label in labels {
        if let Some(c) = country(label) {
            *counts.entry(c.code).or_default() += 1;
        } else {
            unknown += 1;
        }
    }
    (
        countries()
            .iter()
            .filter_map(|c| counts.get(c.code).map(|&v| (c, v)))
            .collect(),
        unknown,
    )
}
pub(super) fn outlines() -> &'static [Vec<(f32, f32)>] {
    static OUTLINES: OnceLock<Vec<Vec<(f32, f32)>>> = OnceLock::new();
    OUTLINES.get_or_init(|| {
        include_str!("atlas-outlines.txt")
            .lines()
            .map(|ring| {
                ring.split_ascii_whitespace()
                    .map(|p| {
                        let (x, y) = p.split_once(',').expect("map pair");
                        (
                            x.parse::<f32>().expect("map x") / 10.0,
                            y.parse::<f32>().expect("map y") / 10.0,
                        )
                    })
                    .collect()
            })
            .collect()
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_country_and_unplaced() {
        assert_eq!(countries().len(), 177);
        assert_eq!(outlines().len(), 217);
        assert!(countries()
            .iter()
            .all(|c| c.lon.abs() <= 180.0 && c.lat.abs() <= 90.0));
        assert!(outlines().iter().all(|ring| ring.len() >= 4
            && ring
                .iter()
                .all(|&(x, y)| x.abs() <= 180.0 && y.abs() <= 90.0)));
        assert_eq!(country("United States").unwrap().code, "USA");
        assert_eq!(country(" canada ").unwrap().code, "CAN");
        assert_eq!(country("United Kingdom").unwrap().code, "GBR");
        assert!(country("Portland, Maine").is_none());
        assert!(country("North America").is_none());
        assert!(country("").is_none());
        assert!(Filter::Country("USA").matches("USA"));
        assert!(Filter::Region("North America").matches("Canada"));
        assert!(Filter::Region("North America").matches("North America"));
        assert!(!Filter::Region("North America").matches("Japan"));
        let (counts, unknown) = totals(["USA", "United States", "Canada", "North America", ""]);
        assert_eq!(unknown, 2);
        assert_eq!(counts.iter().map(|(_, n)| n).sum::<usize>(), 3);
        assert_eq!(counts.iter().find(|(c, _)| c.code == "USA").unwrap().1, 2);
        assert!(Filter::Unplaced.matches("North America"));
        assert!(!Filter::Unplaced.matches("Canada"));
        assert_eq!(Filter::All.label(), "All locations");
    }
}
