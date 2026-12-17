//! Open PDFs with `craft-pdf` and show their pages as `craft-pages` thumbnails: two equal panels, one above the
//! other, each opened by its button or by dropping a file on it.
//! `cargo run -p pdf-thumbnails`
mod document;

use craft_behavior::placement::Defaults;
use craft_behavior::{EditEvent, Selection};
use craft_dialogs::{Answer, Dialogs, FileDialog};
use craft_host::Wake;
use craft_pages::ui::thumbnails::{PageThumbnails, ThumbnailArrangement, ThumbnailEvent, moved_page};
use craft_theme::ModeChoice;
use craft_ui::buttons::Button;
use craft_ui::contract::Show as _;
use craft_ui::display::{Shade, Text};
use craft_ui::runtime::env::{RootEnv, WindowKey};
use craft_ui::runtime::frame::{FrameInput, FrameOutput};
use craft_ui::shell::AppShell;
use craft_ui::shell::app::{AppSpec, ShellApp};
use craft_ui::style::DataColor;
use document::Document;
use egui::{Color32, Context, Rect, Ui, UiBuilder};
use std::path::Path;

/// The paper a page shows while its picture is still being rendered.
const PAPER: DataColor = DataColor::new(Color32::WHITE);

/// What is shown in one panel: its document, which pages are picked and which is current.
struct Panel {
    document: Option<Document>,
    picked: Selection<usize>,
    current: usize,
    zoom: f64,
    status: Option<String>,
    /// The panel's rectangle in the last pass, to tell which panel a drop landed on.
    rect: Rect,
}

impl Panel {
    fn new() -> Self {
        Panel { document: None, picked: Selection::default(), current: 0, zoom: 1.0, status: None, rect: Rect::NOTHING }
    }

    fn open(&mut self, path: &Path) {
        match Document::open(path) {
            Ok(document) => {
                self.document = Some(document);
                self.picked = Selection::default();
                self.current = 0;
                self.status = None;
            }
            Err(message) => self.status = Some(message),
        }
    }

    /// Applies what the thumbnails reported.
    fn apply(&mut self, events: Vec<ThumbnailEvent>) {
        let Some(document) = &mut self.document else { return };
        for event in events {
            match event {
                ThumbnailEvent::Go(page) => self.current = page,
                ThumbnailEvent::Reorder(EditEvent::Commit { after: mv, .. } | EditEvent::Set { after: mv, .. }) => {
                    let count = document.order.len();
                    let mut order = document.order.clone();
                    for (page, source) in document.order.iter().enumerate() {
                        order[moved_page(&mv, page, count)] = *source;
                    }
                    self.current = moved_page(&mv, self.current, count);
                    document.order = order;
                    self.picked = Selection::default();
                }
                ThumbnailEvent::Delete(pages) => {
                    let mut index = 0;
                    document.order.retain(|_| {
                        index += 1;
                        !pages.contains(&(index - 1))
                    });
                    self.current = self.current.min(document.order.len().saturating_sub(1));
                    self.picked = Selection::default();
                }
                _ => {}
            }
        }
    }
}

/// Which panel asked for a file.
#[derive(Clone, Copy)]
enum Target {
    Upper,
    Lower,
}

struct App {
    panels: [Panel; 2],
    dialogs: Dialogs<Target>,
}

impl App {
    fn new(ctx: &Context) -> Self {
        let ctx = ctx.clone();
        App { panels: [Panel::new(), Panel::new()], dialogs: Dialogs::new(Wake::new(move || ctx.request_repaint())) }
    }

    fn panel(&mut self, target: Target) -> &mut Panel {
        &mut self.panels[target as usize]
    }

    /// One panel: the Open button and the file's name over the thumbnails, or a hint while it has no document.
    fn show_panel(&mut self, ui: &mut Ui, target: Target, rect: Rect) {
        let mut ask = false;
        let panel = self.panel(target);
        panel.rect = rect;
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.set_clip_rect(rect);
            ui.horizontal(|ui| {
                ask = Button::new("Open PDF…").show(ui).clicks > 0;
                if let Some(document) = &panel.document {
                    Text::new(document.title()).show(ui);
                }
            });
            if let Some(status) = &panel.status {
                Text::new(status.clone()).shade(Shade::Muted).show(ui);
            }
            let Panel { document, picked, current, zoom, .. } = panel;
            match document {
                Some(document) => {
                    let name = match target {
                        Target::Upper => "Upper pages",
                        Target::Lower => "Lower pages",
                    };
                    let events = PageThumbnails::new(name, &*document, picked, *current, PAPER)
                        .arrangement(ThumbnailArrangement::SingleRow)
                        .size(zoom)
                        .show(ui)
                        .events;
                    panel.apply(events);
                }
                None => {
                    Text::new("Open a PDF or drop one here").shade(Shade::Faint).show(ui);
                }
            }
        });
        if ask {
            let dialog = FileDialog::open().title("Open PDF").filter("PDF", &["pdf"]);
            self.dialogs.ask(dialog, target);
        }
    }
}

impl ShellApp for App {
    fn frame_input(&mut self) -> FrameInput {
        // Light or dark as the OS reports it (the OS's contrast is the default).
        FrameInput::new(RootEnv::default().mode(ModeChoice::System))
    }

    fn output(&mut self, _: FrameOutput) {}

    fn ui(&mut self, ui: &mut Ui) {
        for (target, answer) in self.dialogs.take_answers() {
            match answer {
                Answer::Paths(paths) => {
                    if let Some(path) = paths.first() {
                        self.panel(target).open(path);
                    }
                }
                Answer::Unavailable(message) => self.panel(target).status = Some(message),
                _ => {}
            }
        }

        // Files dropped on the window go to the panel under the pointer, the upper one when it is unknown.
        let dropped = ui.ctx().input(|input| input.raw.dropped_files.clone());
        if let Some(path) = dropped.first().map(|file| file.path().to_path_buf()) {
            let pointer = ui.ctx().input(|input| input.pointer.latest_pos());
            let lower = pointer.is_some_and(|at| self.panels[1].rect.contains(at));
            self.panel(if lower { Target::Lower } else { Target::Upper }).open(&path);
        }

        // The shell paints the window in the theme's surface and sets up the theme scope; it adds no bars of its own.
        AppShell::new(WindowKey::main())
            .body_label("PDF thumbnails")
            .body(|ui, _, app: &mut App| {
                let (upper, lower) = ui.max_rect().split_top_bottom_at_fraction(0.5);
                app.show_panel(ui, Target::Upper, upper.shrink(4.0));
                app.show_panel(ui, Target::Lower, lower.shrink(4.0));
            })
            .show(ui, self);
        self.dialogs.show_pending(None::<&eframe::Frame>);
    }
}

fn main() {
    let spec = AppSpec::new("pdf-thumbnails", "PDF thumbnails", Defaults::new([960.0, 800.0], [480.0, 400.0]));
    if let Err(error) = craft_ui::shell::app::run(spec, App::new) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
