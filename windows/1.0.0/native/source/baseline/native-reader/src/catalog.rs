use crate::{resume, Passage};
use std::{io, path::Path};

pub struct Reading {
    pub address: Passage,
    pub text: String,
}

pub struct Catalog(Vec<Reading>, std::collections::HashMap<Passage, usize>, Option<String>);

impl Catalog {
    pub(crate) fn indexed(rows: Vec<Reading>) -> Self {
        let index = rows.iter().enumerate().map(|(i, row)| (row.address.clone(), i)).collect();
        Self(rows, index, None)
    }

    pub fn demo() -> Self {
        Self::indexed(
            [
                (2, 4, "The workshop opened before sunrise."),
                (3, 7, "A blue pencil rolled across the table."),
                (3, 8, "The apprentice caught it beside the ruler."),
                (4, 1, "At dusk the last lamp went out."),
            ]
            .into_iter()
            .map(|(chapter, verse, text)| Reading {
                address: Passage::new("Sample Book", chapter, verse, "demo").unwrap(),
                text: text.into(),
            })
            .collect(),
        )
    }

    fn index(&self, address: &Passage) -> Option<usize> {
        self.1.get(address).copied()
    }

    pub fn lookup(&self, address: &Passage) -> Option<&Reading> {
        self.index(address).map(|i| &self.0[i])
    }

    pub fn resume(&self, path: &Path) -> io::Result<Option<&Reading>> {
        Ok(resume(path, |p| self.index(p).is_some())?.and_then(|p| self.lookup(&p)))
    }

    /// Follow catalog order even across gaps in the sample.
    pub fn next(&self, address: &Passage) -> Option<&Reading> {
        self.0.get(self.index(address)? + 1)
    }

    pub fn previous(&self, address: &Passage) -> Option<&Reading> {
        self.0.get(self.index(address)?.checked_sub(1)?)
    }
}

impl Catalog {
    pub fn first(&self) -> Option<&Reading> {
        self.0.first()
    }
}

impl Catalog {
    pub fn import(path: &Path) -> io::Result<Self> {
        use std::io::Read;
        const MAX: u64 = 16 * 1024 * 1024;
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("tsv"))
            || path
                .to_string_lossy()
                .replace('/', "\\")
                .starts_with("\\\\")
        {
            return Err(io::Error::other(
                "Choose a local .tsv file, not a network path",
            ));
        }
        if !path.metadata()?.is_file() {
            return Err(io::Error::other("Choose a regular TSV file"));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(MAX + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX {
            return Err(io::Error::other("Reduce the TSV to 16 MiB or less"));
        }
        let data =
            std::str::from_utf8(&bytes).map_err(|_| io::Error::other("Save the TSV as UTF-8"))?;
        let mut catalog = Self::parse(data)?;
        #[cfg(feature = "local-study-json")]
        {
            use sha2::{Digest, Sha256};
            catalog.2 = Some(format!("{:X}", Sha256::digest(&bytes)));
        }
        Ok(catalog)
    }

    /// Exact loaded file bytes, available for native local imports. Not a license claim.
    pub fn imported_sha256(&self) -> Option<&str> {
        self.2.as_deref()
    }

    pub fn parse(data: &str) -> io::Result<Self> {
        let mut lines = data.trim_start_matches('\u{feff}').lines();
        if lines.next() != Some("edition\tbook\tchapter\tverse\ttext") {
            return Err(io::Error::other(
                "Line 1 needs five tab-separated headings: edition, book, chapter, verse, text",
            ));
        }
        let mut rows: Vec<Reading> = Vec::new();
        let mut books = std::collections::HashSet::new();
        for (i, line) in lines.enumerate() {
            let err = |reason: &str| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Line {}: {reason}", i + 2),
                )
            };
            if i >= 100_000 {
                return Err(err("Limit the file to 100,000 passages"));
            }
            let mut fields = line.split('\t');
            let (Some(edition), Some(book), Some(ch), Some(v), Some(text), None) = (
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
            ) else {
                return Err(err("Use exactly five tab-separated columns"));
            };
            #[cfg(feature = "local-study-json")]
            if crate::publisher::registered(edition).is_some() {
                return Err(err("Reserved publisher edition ID. Keep the original TSV for recovery"));
            }
            if edition.eq_ignore_ascii_case("demo")
                || edition.trim() != edition
                || book.trim() != book
            {
                return Err(err("Trim IDs and use an edition other than demo"));
            }
            let number = |s: &str, name: &str| {
                s.parse::<u16>()
                    .ok()
                    .filter(|n| *n > 0 && s.bytes().all(|b| b.is_ascii_digit()))
                    .ok_or_else(|| err(&format!("Use 1 to 65535 for {name}")))
            };
            let address=Passage::new(book,number(ch,"chapter")?,number(v,"verse")?,edition).map_err(|_|err("Use 1–80 ASCII letters, digits, spaces, hyphens or underscores for each ID"))?;
            if text.trim().is_empty() || text.len() > 8192 || text.chars().any(char::is_control) {
                return Err(err(
                    "Supply nonblank text up to 8192 bytes without control characters",
                ));
            }
            if let Some(prev) = rows.last().map(|r| &r.address) {
                if prev.edition != edition {
                    return Err(err("Use one edition per file"));
                }
                if prev.book == book
                    && (prev.chapter, prev.verse) >= (address.chapter, address.verse)
                {
                    return Err(err("Remove duplicate references or sort chapters and verses in increasing order"));
                }
                if prev.book != book && books.contains(book) {
                    return Err(err("Keep each book together"));
                }
            }
            books.insert(book);
            rows.push(Reading {
                address,
                text: text.to_owned(),
            });
        }
        if rows.is_empty() {
            return Err(io::Error::other(
                "Add at least one passage below the header",
            ));
        }
        Ok(Self::indexed(rows))
    }

    pub fn search(&self, query: &str) -> Vec<Passage> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.0
            .iter()
            .filter(|r| {
                let p = &r.address;
                format!("{} {}:{}", p.book, p.chapter, p.verse)
                    .to_lowercase()
                    .contains(&q)
                    || r.text.to_lowercase().contains(&q)
            })
            .take(51)
            .map(|r| r.address.clone())
            .collect()
    }
}

#[test]
fn import_validation() {
    let header = "edition\tbook\tchapter\tverse\ttext\n";
    for bad in [
        "x\tB\t0\t1\ttext",
        "demo\tB\t1\t1\ttext",
        "x\tB\t1\t1\t ",
        "x\tB\t1\t1\ttext\textra",
        "x\tB\t1\t1\ttext",
        "y\tB\t1\t2\ttext",
        "x\tA\t1\t1\ttext\nx\tB\t2\t1\ttext",
    ] {
        assert!(Catalog::parse(&format!("{header}x\tB\t1\t1\ttext\n{bad}"))
            .err()
            .unwrap()
            .to_string()
            .contains("Line "));
    }
    assert!(Catalog::parse(header).is_err());
    assert!(Catalog::parse("bad header").is_err());
    let c = Catalog::parse(&format!("\u{feff}{header}x\tB\t1\t1\tCafé\r\n")).unwrap();
    assert_eq!(c.search("CAFÉ"), c.search("B 1:1"));
    assert_eq!(c.search("CAFÉ").len(), 1);
}

impl Catalog {
    pub fn readings(&self) -> &[Reading] {
        &self.0
    }
}
