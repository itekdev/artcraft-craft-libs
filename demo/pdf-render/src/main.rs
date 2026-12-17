//! Open a PDF with `craft-pdf` and render its pages as PNG images.
//! `cargo run -p pdf-render -- <file.pdf> [--out DIR] [--dpi N] [--pages 1,3-5] [--password PW]`
use craft_pdf::interpret::InterpreterSettings;
use craft_pdf::raster::{Options, RenderCache, render};
use craft_png::Layout;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: pdf-render <file.pdf> [--out DIR] [--dpi N] [--pages 1,3-5] [--password PW]";

struct Args {
    input: PathBuf,
    out: PathBuf,
    dpi: f32,
    pages: Option<Vec<(usize, usize)>>,
    password: Option<String>,
}

/// `1,3-5` becomes inclusive 1-based ranges.
fn parse_pages(spec: &str) -> Result<Vec<(usize, usize)>, String> {
    let number = |s: &str| s.trim().parse::<usize>().ok().filter(|n| *n >= 1).ok_or_else(|| format!("invalid page number {s:?} in --pages"));
    spec.split(',')
        .map(|part| match part.split_once('-') {
            Some((a, b)) => Ok((number(a)?, number(b)?)),
            None => number(part).map(|n| (n, n)),
        })
        .collect()
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let mut input = None;
    let mut out = PathBuf::from(".");
    let mut dpi = 150.0_f32;
    let mut pages = None;
    let mut password = None;
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--out" => out = PathBuf::from(value("--out")?),
            "--dpi" => {
                let text = value("--dpi")?;
                dpi = text.parse().map_err(|_| format!("invalid --dpi {text:?}"))?;
                if !(dpi.is_finite() && (1.0..=1200.0).contains(&dpi)) {
                    return Err(format!("--dpi {dpi} is outside 1-1200"));
                }
            }
            "--pages" => pages = Some(parse_pages(&value("--pages")?)?),
            "--password" => password = Some(value("--password")?),
            "-h" | "--help" => return Err(USAGE.to_owned()),
            _ if arg.starts_with("--") => return Err(format!("unknown option {arg}\n{USAGE}")),
            _ if input.is_none() => input = Some(PathBuf::from(arg)),
            _ => return Err(format!("unexpected argument {arg}\n{USAGE}")),
        }
    }
    Ok(Args { input: input.ok_or(USAGE)?, out, dpi, pages, password })
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let bytes = std::fs::read(&args.input).map_err(|e| format!("cannot read {}: {e}", args.input.display()))?;
    let pdf = craft_pdf::open_slice(&bytes, args.password.as_deref()).map_err(|e| format!("cannot open {}: {e}", args.input.display()))?;
    let pages = pdf.pages();
    std::fs::create_dir_all(&args.out).map_err(|e| format!("cannot create {}: {e}", args.out.display()))?;

    let wanted = |number: usize| args.pages.as_ref().is_none_or(|ranges| ranges.iter().any(|(a, b)| (*a..=*b).contains(&number)));
    let stem = args.input.file_stem().map_or_else(|| "page".to_owned(), |s| s.to_string_lossy().into_owned());
    // PDF user space is 72 units per inch.
    let scale = args.dpi / 72.0;
    let options = Options { scale: [scale, scale], background: [255; 4], ..Default::default() };
    let cache = RenderCache::new();
    let settings = InterpreterSettings::default();

    if let Some(ranges) = &args.pages
        && let Some((_, last)) = ranges.iter().find(|(a, b)| a > b || *b > pages.len())
    {
        return Err(format!("--pages is outside the document's {} pages (at {last})", pages.len()));
    }

    let mut failed = 0usize;
    for (index, page) in pages.iter().enumerate().filter(|(i, _)| wanted(i + 1)) {
        let number = index + 1;
        let path = args.out.join(format!("{stem}-{number:03}.png"));
        let result = render(page, &cache, &settings, &options).map_err(|e| e.to_string()).and_then(|raster| {
            let file = File::create(&path).map_err(|e| e.to_string())?;
            // Opaque over the white background, so premultiplied and straight alpha agree.
            craft_png::write_8bit(BufWriter::new(file), raster.width, raster.height, Layout::Rgba, raster.bytes()).map_err(|e| e.to_string())?;
            Ok((raster.width, raster.height, raster.diagnostics))
        });
        match result {
            Ok((w, h, diagnostics)) => {
                let note = if diagnostics.is_empty() { "" } else { " (warnings: some content may be missing)" };
                println!("page {number}: {} {w}x{h}{note}", path.display());
            }
            Err(e) => {
                failed += 1;
                eprintln!("page {number}: {e}");
            }
        }
    }
    if failed > 0 { Err(format!("{failed} page(s) failed")) } else { Ok(()) }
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
