use bibledesk_native_reader::{
    catalog::{Catalog, Reading},
    remember, Passage,
};
use std::{env, io, path::Path};

fn display(reading: &Reading) {
    let p = &reading.address;
    println!(
        "{} {}:{} ({})\n{}",
        p.book, p.chapter, p.verse, p.edition, reading.text
    );
}

fn run() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let catalog = Catalog::demo();
    use bibledesk_native_reader::profile_lock::ProfileLock;
    let _guard;
    let (file, reading) = match args.as_slice() {
        [command, file, book, chapter, verse, edition] if command == "open" => {
            let number = |s: &str| s.parse::<u16>().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Expected positive chapter and verse"));
            let p = Passage::new(book, number(chapter)?, number(verse)?, edition)?;
            _guard = ProfileLock::acquire(Path::new(file))?;
            (file, catalog.lookup(&p).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound,"Passage unavailable in offline catalog"))?)
        }
        [command, file] if matches!(command.as_str(),"resume"|"next"|"previous") => {
            _guard = ProfileLock::acquire(Path::new(file))?;
            let current = catalog.resume(Path::new(file))?;
            if command == "resume" {
                match current {
                    Some(r) => display(r),
                    None => println!("No saved passage available"),
                }
                return Ok(());
            }
            let r = current.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound,"Open a passage first"))?;
            let neighbor = if command == "next" { catalog.next(&r.address) } else { catalog.previous(&r.address) };
            (file, neighbor.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound,format!("No {command} passage")))?)
        }
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput,
            "Usage: open <state-file> <book> <chapter> <verse> <edition> | resume|next|previous <state-file>")),
    };
    remember(Path::new(file), &reading.address)?;
    display(reading);
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
