//! A PDF as a `PageSource`: pages are rendered as jobs on the thumbnail loader's queue.
use craft_pages::ui::view::PageSource;
use craft_pdf::interpret::InterpreterSettings;
use craft_pdf::raster::{Options, RenderCache, render};
use craft_pdf::syntax::Pdf;
use craft_ui::primitives::textures::{LoadFailure, LoadedPicture, Revision, ThumbRender, ThumbRequest, ThumbSource};
use egui::ColorImage;
use kurbo::Size;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// An open PDF and the order its pages are shown in (a page moved or deleted in the panel only changes `order`).
pub struct Document {
    id: u64,
    name: String,
    pdf: Arc<Pdf>,
    /// The PDF page shown at each position.
    pub order: Vec<usize>,
}

impl Document {
    pub fn open(path: &Path) -> Result<Document, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let pdf = craft_pdf::open_slice(&bytes, None).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        let count = pdf.pages().len();
        if count == 0 {
            return Err(format!("{} has no pages", path.display()));
        }
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        Ok(Document { id: NEXT_ID.fetch_add(1, Ordering::Relaxed), name, pdf: Arc::new(pdf), order: (0..count).collect() })
    }

    /// The file's name and page count.
    pub fn title(&self) -> String {
        let n = self.order.len();
        format!("{} ({n} {})", self.name, if n == 1 { "page" } else { "pages" })
    }
}

impl ThumbSource<usize> for Document {
    fn revision(&self, key: &usize, request: &ThumbRequest) -> Revision {
        Revision::of(&(self.id, self.order.get(*key).copied(), request.side))
    }

    fn render(&self, key: &usize, request: &ThumbRequest) -> ThumbRender {
        let Some(&page) = self.order.get(*key) else { return ThumbRender::Blank };
        let pdf = Arc::clone(&self.pdf);
        let side = request.side as f32;
        ThumbRender::Later(Box::new(move |_| {
            let pages = pdf.pages();
            let page = pages.get(page).ok_or(LoadFailure::Missing)?;
            let (w, h) = page.render_dimensions();
            let scale = side / w.max(h).max(1.0);
            let options = Options { scale: [scale, scale], background: [255; 4], ..Default::default() };
            let raster =
                render(page, &RenderCache::new(), &InterpreterSettings::default(), &options).map_err(|e| LoadFailure::Message(e.to_string()))?;
            let size = [raster.width as usize, raster.height as usize];
            Ok(LoadedPicture::Image(ColorImage::from_rgba_unmultiplied(size, raster.bytes())))
        }))
    }
}

impl PageSource for Document {
    fn page_count(&self) -> usize {
        self.order.len()
    }

    fn page_size(&self, page: usize) -> Size {
        let pages = self.pdf.pages();
        let source = self.order.get(page).and_then(|&p| pages.get(p));
        source.map_or(Size::new(612.0, 792.0), |p| {
            let (w, h) = p.render_dimensions();
            Size::new(f64::from(w), f64::from(h))
        })
    }
}
