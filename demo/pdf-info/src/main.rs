//! Open a PDF with `craft-pdf` and print its document properties as JSON.
//! `cargo run -p pdf-info -- <file.pdf> [password]`
use craft_pdf::syntax::object::DateTime;
use serde::Serialize;
use std::process::ExitCode;

#[derive(Serialize)]
struct Info {
    file: String,
    file_size_bytes: usize,
    pdf_version: String,
    encrypted: bool,
    page_count: usize,
    title: Option<String>,
    author: Option<String>,
    subject: Option<String>,
    keywords: Option<String>,
    creator: Option<String>,
    producer: Option<String>,
    creation_date: Option<String>,
    modification_date: Option<String>,
    pages: Vec<PageInfo>,
}

#[derive(Serialize)]
struct PageInfo {
    number: usize,
    width_pt: f32,
    height_pt: f32,
    rotation: String,
}

fn text(bytes: &Option<Vec<u8>>) -> Option<String> {
    let b = bytes.as_deref()?;
    // PDF text strings are UTF-16BE with a BOM, or PDFDocEncoding (ASCII-compatible in practice).
    if let Some(rest) = b.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    Some(String::from_utf8_lossy(b).into_owned())
}

fn date(d: &Option<DateTime>) -> Option<String> {
    let d = d.as_ref()?;
    let sign = if d.utc_offset_hour < 0 { '-' } else { '+' };
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
        d.year,
        d.month,
        d.day,
        d.hour,
        d.minute,
        d.second,
        d.utc_offset_hour.unsigned_abs(),
        d.utc_offset_minute
    ))
}

fn describe(path: &str, bytes: &[u8], password: Option<&str>) -> Result<Info, craft_pdf::OpenError> {
    let pdf = craft_pdf::open_slice(bytes, password)?;
    let meta = pdf.metadata();
    let pages = pdf
        .pages()
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (width_pt, height_pt) = p.render_dimensions();
            PageInfo { number: i + 1, width_pt, height_pt, rotation: format!("{:?}", p.rotation()) }
        })
        .collect::<Vec<_>>();
    Ok(Info {
        file: path.to_owned(),
        file_size_bytes: bytes.len(),
        pdf_version: format!("{:?}", pdf.version()),
        encrypted: pdf.is_encrypted(),
        page_count: pages.len(),
        title: text(&meta.title),
        author: text(&meta.author),
        subject: text(&meta.subject),
        keywords: text(&meta.keywords),
        creator: text(&meta.creator),
        producer: text(&meta.producer),
        creation_date: date(&meta.creation_date),
        modification_date: date(&meta.modification_date),
        pages,
    })
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: pdf-info <file.pdf> [password]")?;
    let password = args.next();
    let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let info = describe(&path, &bytes, password.as_deref()).map_err(|e| format!("cannot open {path}: {e}"))?;
    let json = serde_json::to_string_pretty(&info).map_err(|e| e.to_string())?;
    println!("{json}");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
    }
}
