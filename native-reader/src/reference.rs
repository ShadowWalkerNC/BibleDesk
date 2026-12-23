//! Shared exact verse lookup and chapter comparison. No user profile or filesystem access.
use crate::{
    catalog::{Catalog, Reading},
    Passage,
};

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .collect::<String>()
        .to_ascii_lowercase()
}

pub fn resolve(catalog: &Catalog, input: &str) -> Result<Passage, &'static str> {
    let hint = "Enter a single verse, for example John 3:16";
    let (left, v) = input.trim().rsplit_once(':').ok_or(hint)?;
    let left = left.trim_end();
    let name = left.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = |s: &str| s.trim().parse::<u16>().ok().filter(|n| *n > 0).ok_or(hint);
    let chapter = number(&left[name.len()..])?;
    let verse = number(v)?;
    let key = normalize(name);
    if key.is_empty() {
        return Err(hint);
    }
    let alias = match key.as_str() {
        "jn" => "john",
        "1jn" => "1john",
        "2jn" => "2john",
        "3jn" => "3john",
        "mt" => "matthew",
        "mk" => "mark",
        "lk" => "luke",
        "joh" => "john",
        "ps" | "psa" => "psalms",
        "gn" => "genesis",
        "exod" => "exodus",
        "dt" => "deuteronomy",
        "josh" => "joshua",
        "1kgs" => "1kings",
        "2kgs" => "2kings",
        "1chr" => "1chronicles",
        "2chr" => "2chronicles",
        "prv" => "proverbs",
        "eccl" => "ecclesiastes",
        "sg" => "songofsolomon",
        "ezk" => "ezekiel",
        "jas" => "james",
        "phlm" => "philemon",
        "phil" => "philippians",
        "1thess" => "1thessalonians",
        "2thess" => "2thessalonians",
        "1pet" => "1peter",
        "2pet" => "2peter",
        "1cor" => "1corinthians",
        "2cor" => "2corinthians",
        "1tim" => "1timothy",
        "2tim" => "2timothy",
        _ => "",
    };
    let mut best = 0;
    let mut book = "";
    let mut ambiguous = false;
    let mut last = "";
    for r in catalog.readings() {
        let b = r.address.book.as_str();
        if b == last {
            continue;
        }
        last = b;
        let full = normalize(b);
        let score = if b == name.trim() {
            4
        } else if full == key {
            3
        } else if full == alias {
            2
        } else if key.len() >= 2 && full.starts_with(&key) {
            1
        } else {
            continue;
        };
        if score > best {
            book = b;
            best = score;
            ambiguous = false;
        } else if score == best {
            ambiguous = true;
        }
    }
    if ambiguous {
        return Err("Ambiguous book. Enter the full name.");
    }
    if best == 0 {
        return Err("Unknown book in this edition");
    }
    let p = Passage::new(
        book,
        chapter,
        verse,
        &catalog.first().ok_or(hint)?.address.edition,
    )
    .map_err(|_| hint)?;
    catalog
        .lookup(&p)
        .map(|r| r.address.clone())
        .ok_or("Verse unavailable in this edition")
}

/// The editions are compared by exact book/chapter/verse identifier, not
/// reconstructed versification or word alignment. A verse only found in one
/// edition remains in the union and its other cell is explicitly unavailable.
pub struct AlignedVerse<'a> {
    pub number: u16,
    pub primary: Option<&'a Reading>,
    pub secondary: Option<&'a Reading>,
}

pub fn chapter_alignment<'a>(
    primary: &'a Catalog,
    secondary: &'a Catalog,
    book: &str,
    chapter: u16,
) -> Vec<AlignedVerse<'a>> {
    use std::collections::BTreeMap;
    let mut rows = BTreeMap::new();
    for r in primary
        .readings()
        .iter()
        .filter(|r| r.address.book == book && r.address.chapter == chapter)
    {
        rows.insert(r.address.verse, (Some(r), None));
    }
    for r in secondary
        .readings()
        .iter()
        .filter(|r| r.address.book == book && r.address.chapter == chapter)
    {
        rows.entry(r.address.verse).or_insert((None, None)).1 = Some(r);
    }
    rows.into_iter()
        .map(|(number, (primary, secondary))| AlignedVerse {
            number,
            primary,
            secondary,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn union_preserves_missing_verses_and_direct_jump() {
        let header = "edition\tbook\tchapter\tverse\ttext\n";
        let a = Catalog::parse(&format!(
            "{header}A\tJohn\t3\t1\tone\nA\tJohn\t3\t3\tthree\n"
        ))
        .unwrap();
        let b = Catalog::parse(&format!(
            "{header}B\tJohn\t3\t2\ttwo\nB\tJohn\t3\t3\tthree alternate\n"
        ))
        .unwrap();
        let rows = chapter_alignment(&a, &b, "John", 3);
        assert_eq!(rows.iter().map(|r| r.number).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(rows[0].secondary.is_none());
        assert!(rows[1].primary.is_none());
        assert_eq!(rows[2].secondary.unwrap().text, "three alternate");
        assert_eq!(resolve(&a, "Jn. 3:3").unwrap().verse, 3);
        assert!(resolve(&a, "Jn. 3:2").is_err());
        assert!(chapter_alignment(&a, &b, "Luke", 3).is_empty());
    }
}
