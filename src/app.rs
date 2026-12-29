//! The window: menu bar, settings panel, the sheet and the keyboard.
use crate::doc::{
    Change, Document, Loaded, Machine, PageSetup, Paper, TWIPS_PER_INCH, TWIPS_PER_POINT, TypeSettings, Typed,
};
use crate::presets::{LONGEST_NAME, Presets};
use crate::render::{PxRect, Sheet, palette, sample};
use crate::{export, fonts, strike};
use eframe::egui::{
    self, Color32, ColorImage, DragValue, Event, ImeEvent, Key, Modifiers, Pos2, Rect, RichText,
    Sense, Slider, Stroke, TextureHandle, TextureOptions, Vec2, ViewportCommand, pos2, vec2,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

const EXTENSION: &str = "typeit";
const DESK: Color32 = Color32::from_rgb(74, 78, 76);
const CARRIAGE: Color32 = Color32::from_rgb(176, 44, 36);
/// Interface points per inch of paper at 100%.
const POINTS_PER_INCH: f32 = 96.0;
/// Desk visible around the sheet.
const DESK_MARGIN: f32 = 28.0;
/// Past this many edits at once, redrawing the sheet whole is quicker.
const MANY_CHANGES: usize = 48;

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Font,
    Type,
    Document,
}

#[derive(Clone, Copy, PartialEq)]
enum Zoom {
    /// The whole sheet is visible.
    Fit,
    Scale(f32),
}

/// What to do once the user has dealt with unsaved changes.
#[derive(Clone, Debug, PartialEq)]
enum Next {
    New,
    Load,
    Close,
}

/// Results from dialogs and jobs running off the interface thread.
enum Reply {
    SaveTo(PathBuf),
    LoadFrom(PathBuf),
    PdfTo(PathBuf),
    PngTo(PathBuf),
    Finished(String),
    Dismissed,
}

/// Screen points per pixel of a setting's examples, which are 300 dpi.
const EXAMPLE_SCALE: f32 = 1.25;

/// One slider in the Type Settings panel.
struct Setting {
    label: &'static str,
    help: &'static str,
    field: fn(&mut TypeSettings) -> &mut f32,
    /// Characters in the examples.
    sample: &'static str,
    /// The other settings in the examples: clean, except for what this
    /// setting needs in order to show.
    backdrop: TypeSettings,
}

/// One part of the simulated key strike.
struct Layer {
    title: &'static str,
    help: &'static str,
    settings: &'static [Setting],
}

const LAYERS: &[Layer] = &[
    Layer {
        title: "Key wear",
        help: "Damage to the metal type. Each key has its own, and repeats it every time.",
        settings: &[
            Setting {
                label: "Worn type",
                help: "How chipped and flattened the letters on the keys are.",
                field: |s| &mut s.wear,
                sample: "seen",
                backdrop: TypeSettings { tooth: 0.4, ..TypeSettings::clean() },
            },
            Setting {
                label: "Clogged type",
                help: "How much ink and lint has packed into small loops, on the keys that collect it.",
                field: |s| &mut s.clog,
                sample: "aged",
                backdrop: TypeSettings::clean(),
            },
        ],
    },
    Layer {
        title: "Strike pressure",
        help: "How hard the keys are hit.",
        settings: &[
            Setting {
                label: "Pressure",
                help: "A light touch leaves thin, broken strokes. A heavy one makes them fat.",
                field: |s| &mut s.pressure,
                sample: "aged",
                backdrop: TypeSettings { tooth: 0.5, ..TypeSettings::clean() },
            },
            Setting {
                label: "Unevenness",
                help: "How much the pressure varies between fingers and from one strike to the next.",
                field: |s| &mut s.unevenness,
                sample: "seen",
                backdrop: TypeSettings { tooth: 0.5, ..TypeSettings::clean() },
            },
        ],
    },
    Layer {
        title: "Ribbon",
        help: "The inked cloth between the key and the paper.",
        settings: &[
            Setting {
                label: "Dryness",
                help: "How much of the ribbon's ink has been used up.",
                field: |s| &mut s.dryness,
                sample: "seen",
                backdrop: TypeSettings { tooth: 0.4, weave: 0.3, ..TypeSettings::clean() },
            },
            Setting {
                label: "Fading",
                help: "How much the ink runs low and recovers along each line.",
                field: |s| &mut s.fading,
                sample: "seen",
                backdrop: TypeSettings { tooth: 0.3, ..TypeSettings::clean() },
            },
            Setting {
                label: "Cloth weave",
                help: "How clearly the ribbon's threads show in the letters.",
                field: |s| &mut s.weave,
                sample: "seen",
                backdrop: TypeSettings { dryness: 0.3, ..TypeSettings::clean() },
            },
        ],
    },
    Layer {
        title: "Ink on paper",
        help: "What the paper does with the ink.",
        settings: &[
            Setting {
                label: "Paper roughness",
                help: "How much ink misses the hollows between the paper's fibres.",
                field: |s| &mut s.tooth,
                sample: "seen",
                backdrop: TypeSettings::clean(),
            },
            Setting {
                label: "Bleed",
                help: "How far ink creeps along the fibres, softening the edges.",
                field: |s| &mut s.bleed,
                sample: "seen",
                backdrop: TypeSettings::clean(),
            },
        ],
    },
    Layer {
        title: "Misalignment",
        help: "How far letters land from where they should.",
        settings: &[
            Setting {
                label: "Bent keys",
                help: "Letters that always sit high, low or crooked, the same way every time.",
                field: |s| &mut s.alignment,
                sample: "seen",
                backdrop: TypeSettings::clean(),
            },
            Setting {
                label: "Wobble",
                help: "Looseness that moves every strike a little differently.",
                field: |s| &mut s.wobble,
                sample: "seen",
                backdrop: TypeSettings::clean(),
            },
        ],
    },
];

pub struct App {
    doc: Document,
    path: Option<PathBuf>,
    panel: Option<Panel>,
    zoom: Zoom,
    metric: bool,
    message: String,
    presets: Presets,
    /// The name being typed for a new preset.
    preset_name: String,
    /// The preset whose Delete button waits for a second click.
    deleting: Option<String>,
    /// Waiting on the "save changes?" question.
    asking: Option<Next>,
    /// Do this as soon as the document is saved.
    after_save: Option<Next>,
    closing: bool,
    /// Keyboard input claimed by the typewriter.
    keys: Vec<Event>,
    /// Scroll the carriage into view.
    follow: bool,
    title: String,

    sheet: Option<(usize, Sheet)>,
    texture: Option<TextureHandle>,
    /// Paper colour the texture was drawn with.
    tint: [Color32; 256],

    /// Pictures of the effects, by setting, position and typeface.
    examples: HashMap<(String, usize, usize), TextureHandle>,

    replies: Receiver<Reply>,
    reply: Sender<Reply>,
    /// A dialog or job is under way.
    busy: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, file: Option<PathBuf>, presets: Option<PathBuf>) -> Self {
        install_fonts(ctx);
        std::thread::spawn(strike::prepare);
        ctx.set_theme(egui::Theme::Light);
        // Ctrl and +/- change the size of the sheet, not of the interface.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let (reply, replies) = channel();
        let (presets, problem) = Presets::open(presets);
        let mut app = Self {
            doc: Document::new(),
            path: None,
            panel: None,
            zoom: Zoom::Fit,
            metric: false,
            message: problem.unwrap_or_default(),
            presets,
            preset_name: String::new(),
            deleting: None,
            asking: None,
            after_save: None,
            closing: false,
            keys: Vec::new(),
            follow: true,
            title: String::new(),
            sheet: None,
            texture: None,
            tint: [Color32::WHITE; 256],
            examples: HashMap::new(),
            replies,
            reply,
            busy: false,
        };
        if let Some(file) = file {
            app.load(&file);
        }
        app
    }

    /// Takes the keyboard for the typewriter unless a field in a panel is
    /// being edited. Tab and the arrows would otherwise move between buttons.
    fn claim_keys(&mut self, ctx: &egui::Context, events: &mut Vec<Event>) {
        if self.asking.is_some() || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        events.retain(|event| {
            let ours = match event {
                // Left in place so that it also closes menus.
                Event::Key { key: Key::Escape, .. } => false,
                Event::Key { .. } | Event::Text(_) | Event::Paste(_) => true,
                Event::Ime(ImeEvent::Commit(_)) => true,
                _ => false,
            };
            if ours {
                self.keys.push(event.clone());
            }
            !ours
        });
    }

    fn type_text(&mut self, text: &str) {
        self.message = match self.doc.type_text(text) {
            Typed::Ok => String::new(),
            Typed::NoSuchKey(ch) => format!("This typeface has no \u{201c}{ch}\u{201d}."),
            Typed::Locked => "End of the line. Press Enter to return the carriage, or use the arrow \
                              keys to go past the margin."
                .into(),
        };
        self.follow = true;
    }

    fn press_keys(&mut self, ctx: &egui::Context) {
        for event in std::mem::take(&mut self.keys) {
            match event {
                Event::Text(text) | Event::Ime(ImeEvent::Commit(text)) => self.type_text(&text),
                Event::Paste(text) => self.type_text(&text.replace("\r\n", "\n")),
                Event::Key { key, pressed: true, modifiers, .. } => {
                    self.press(ctx, key, modifiers);
                }
                _ => {}
            }
        }
    }

    fn press(&mut self, ctx: &egui::Context, key: Key, modifiers: Modifiers) {
        // AltGr reports as Ctrl+Alt on some systems and types characters.
        let command = modifiers.command && !modifiers.alt;
        // Whole steps; half steps with Shift; single points with Ctrl.
        let step = |whole: i32| match (command, modifiers.shift) {
            (true, _) => TWIPS_PER_POINT,
            (_, true) => whole / 2,
            _ => whole,
        };
        let across = step(self.doc.machine.pitch);
        let down = step(self.doc.setup.line_feed);
        let page = self.doc.carriage.page;
        match key {
            Key::Enter if command => self.doc.next_sheet(),
            Key::Enter => self.type_text("\n"),
            Key::Tab => self.type_text("\t"),
            Key::Backspace => self.doc.backspace(),
            Key::Delete => self.doc.delete(),
            Key::ArrowLeft => self.doc.nudge(-across, 0),
            Key::ArrowRight => self.doc.nudge(across, 0),
            Key::ArrowUp => self.doc.nudge(0, -down),
            Key::ArrowDown => self.doc.nudge(0, down),
            Key::Home if command => self.doc.home(),
            Key::Home => self.doc.start_of_line(),
            Key::End => self.doc.end_of_line(),
            Key::PageUp => self.doc.go_to_page(page.saturating_sub(1)),
            Key::PageDown => self.doc.go_to_page(page + 1),
            Key::S if command => self.save(ctx, modifiers.shift),
            Key::O if command => self.attempt(ctx, Next::Load),
            Key::N if command => self.attempt(ctx, Next::New),
            Key::P if command => self.print(ctx),
            Key::Q if command => ctx.send_viewport_cmd(ViewportCommand::Close),
            Key::Z if command && modifiers.shift => self.doc.redo(),
            Key::Z if command => self.doc.undo(),
            Key::Y if command => self.doc.redo(),
            Key::Plus | Key::Equals if command => self.zoom_by(1.15),
            Key::Minus if command => self.zoom_by(1.0 / 1.15),
            Key::Num0 if command => self.zoom = Zoom::Fit,
            _ => return,
        }
        self.follow = true;
    }

    // ---- files and printing ----------------------------------------------

    /// Runs `job` on its own thread; its reply arrives in a later frame.
    fn start(&mut self, ctx: &egui::Context, job: impl FnOnce() -> Reply + Send + 'static) {
        self.busy = true;
        let (reply, ctx) = (self.reply.clone(), ctx.clone());
        std::thread::spawn(move || {
            // Even a job that panics must not leave the interface waiting.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            let _ = reply.send(result.unwrap_or_else(|_| Reply::Finished("That did not work.".into())));
            ctx.request_repaint();
        });
    }

    fn file_name(&self) -> String {
        let stem = self.path.as_ref().and_then(|p| p.file_stem());
        stem.map_or("Untitled".into(), |s| s.to_string_lossy().into_owned())
    }

    /// Asks for a file name to write to.
    fn choose_target(
        &mut self,
        ctx: &egui::Context,
        kind: &str,
        extension: &'static str,
        then: fn(PathBuf) -> Reply,
    ) {
        if self.busy {
            self.after_save = None;
            self.message = "Finish with the dialog that is already open first.".into();
            return;
        }
        let mut dialog = rfd::AsyncFileDialog::new()
            .add_filter(kind, &[extension])
            .set_file_name(format!("{}.{extension}", self.file_name()));
        if let Some(folder) = self.path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(folder);
        }
        let chosen = dialog.save_file();
        self.start(ctx, move || match pollster::block_on(chosen) {
            Some(file) => {
                let target = with_extension(file.path(), extension);
                // The dialog only asked about replacing the name it was given.
                if target != file.path() && target.exists() {
                    Reply::Finished(format!("{} already exists. Choose another name.", target.display()))
                } else {
                    then(target)
                }
            }
            None => Reply::Dismissed,
        });
    }

    fn save(&mut self, ctx: &egui::Context, choose: bool) {
        match self.path.clone() {
            Some(path) if !choose => self.save_to(ctx, path),
            _ => self.choose_target(ctx, "TypeIt document", EXTENSION, Reply::SaveTo),
        }
    }

    fn save_to(&mut self, ctx: &egui::Context, path: PathBuf) {
        match export::write_file(&path, self.doc.to_json().as_bytes()) {
            Ok(()) => {
                self.doc.mark_saved(self.doc.revision());
                self.message = format!("Saved {}.", path.display());
                self.path = Some(path);
                if let Some(next) = self.after_save.take() {
                    self.proceed(ctx, next);
                }
            }
            Err(error) => {
                self.after_save = None;
                self.message = format!("Could not save {}: {error}", path.display());
            }
        }
    }

    fn load(&mut self, path: &Path) {
        let result = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|json| Document::from_json(&json));
        match result {
            Ok(Loaded { doc, missing_fonts, older_effects }) => {
                self.doc = doc;
                self.path = Some(path.to_owned());
                self.message = if !missing_fonts.is_empty() {
                    let missing = missing_fonts.join(", ");
                    let stand_in = fonts::get(fonts::default_index()).name;
                    format!("Loaded. TypeIt does not include {missing}, so this shows {stand_in} instead.")
                } else if older_effects {
                    "Loaded. This document used the earlier type effects and now shows the new ones.".into()
                } else {
                    format!("Loaded {}.", path.display())
                };
                self.sheet = None;
                self.follow = true;
            }
            Err(error) => self.message = format!("Could not load {}: {error}", path.display()),
        }
    }

    /// Starts something that would discard the document, asking first if it
    /// has unsaved changes.
    fn attempt(&mut self, ctx: &egui::Context, next: Next) {
        if self.doc.is_modified() {
            self.asking = Some(next);
        } else {
            self.proceed(ctx, next);
        }
    }

    fn proceed(&mut self, ctx: &egui::Context, next: Next) {
        match next {
            Next::New => {
                // Keep the paper, type and effects the user has set up.
                let (setup, settings, machine) = (self.doc.setup, self.doc.settings, self.doc.machine);
                self.doc = Document::new();
                self.doc.set_setup(setup);
                self.doc.set_settings(settings);
                self.doc.set_machine(machine);
                self.doc.mark_saved(self.doc.revision());
                self.path = None;
                self.sheet = None;
                self.message.clear();
            }
            Next::Load if !self.busy => {
                let mut dialog =
                    rfd::AsyncFileDialog::new().add_filter("TypeIt document", &[EXTENSION]);
                if let Some(folder) = self.path.as_ref().and_then(|p| p.parent()) {
                    dialog = dialog.set_directory(folder);
                }
                let chosen = dialog.pick_file();
                self.start(ctx, move || match pollster::block_on(chosen) {
                    Some(file) => Reply::LoadFrom(file.path().to_owned()),
                    None => Reply::Dismissed,
                });
            }
            Next::Load => {}
            Next::Close => {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn print(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.message = "Opening the print dialog\u{2026}".into();
        let (doc, title) = (self.doc.clone(), self.file_name());
        self.start(ctx, move || {
            let mm = |twips: i32| twips as f64 / TWIPS_PER_INCH as f64 * 25.4;
            // The printer has its own paper, so its colour is left out.
            let pdf = export::pdf(&doc, Paper::White.rgb());
            let result = export::print(&pdf, &title, mm(doc.setup.width), mm(doc.setup.height));
            Reply::Finished(result.unwrap_or_else(|error| error))
        });
    }

    fn export(&mut self, ctx: &egui::Context, write: impl FnOnce(Document) -> Result<String, String> + Send + 'static) {
        self.message = "Exporting\u{2026}".into();
        let doc = self.doc.clone();
        self.start(ctx, move || {
            Reply::Finished(write(doc).unwrap_or_else(|error| format!("Could not export: {error}")))
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(reply) = self.replies.try_recv() {
            self.busy = false;
            match reply {
                Reply::Dismissed => self.after_save = None,
                Reply::Finished(message) => {
                    self.after_save = None;
                    self.message = message;
                }
                Reply::SaveTo(path) => self.save_to(ctx, path),
                Reply::LoadFrom(path) => self.load(&path),
                Reply::PdfTo(path) => self.export(ctx, move |doc| {
                    let data = export::pdf(&doc, doc.setup.paper.rgb());
                    export::write_file(&path, &data).map_err(|e| e.to_string())?;
                    Ok(format!("Exported {}.", path.display()))
                }),
                Reply::PngTo(path) => self.export(ctx, move |doc| export_images(&doc, &path)),
            }
        }
    }

    // ---- interface -------------------------------------------------------

    fn menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = vec2(10.0, 5.0);
            if ui.button("Save").on_hover_text("Ctrl+S. Ctrl+Shift+S saves under a new name.").clicked() {
                self.save(&ctx, false);
            }
            if ui.button("Load").on_hover_text("Ctrl+O. Ctrl+N starts a new document.").clicked() {
                self.attempt(&ctx, Next::Load);
            }
            ui.menu_button("Print", |ui| {
                if ui.button("Print\u{2026}").clicked() {
                    self.print(&ctx);
                    ui.close();
                }
                if ui.button("Save as PDF\u{2026}").clicked() {
                    self.choose_target(&ctx, "PDF", "pdf", Reply::PdfTo);
                    ui.close();
                }
                if ui.button("Save as image\u{2026}").clicked() {
                    self.choose_target(&ctx, "PNG image", "png", Reply::PngTo);
                    ui.close();
                }
            });
            for (panel, label) in [
                (Panel::Font, "Font"),
                (Panel::Type, "Type Settings"),
                (Panel::Document, "Document Settings"),
            ] {
                let open = self.panel == Some(panel);
                if ui.add(egui::Button::new(label).selected(open)).clicked() {
                    self.panel = (!open).then_some(panel);
                }
            }
        });
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let carriage = self.doc.carriage;
            let setup = &self.doc.setup;
            let column = (carriage.x - setup.left).div_euclid(self.doc.machine.pitch) + 1;
            let line = (carriage.y - setup.top - 240).div_euclid(setup.line_feed) + 1;
            let pages = self.doc.pages().len();
            ui.label(format!("Page {} of {pages}", carriage.page + 1));
            if pages > 1 {
                if ui.add_enabled(carriage.page > 0, egui::Button::new("Previous").small()).clicked() {
                    self.doc.go_to_page(carriage.page - 1);
                }
                if ui.add_enabled(carriage.page + 1 < pages, egui::Button::new("Next").small()).clicked() {
                    self.doc.go_to_page(carriage.page + 1);
                }
            }
            ui.separator();
            ui.label(format!("Line {line}, column {column}"));
            ui.separator();
            if ui.small_button("-").on_hover_text("Smaller").clicked() {
                self.zoom_by(1.0 / 1.15);
            }
            if ui.small_button("+").on_hover_text("Larger").clicked() {
                self.zoom_by(1.15);
            }
            if ui.add(egui::Button::new("Whole page").small().selected(self.zoom == Zoom::Fit)).clicked() {
                self.zoom = Zoom::Fit;
            }
            ui.separator();
            ui.add(egui::Label::new(&self.message).truncate());
        });
    }

    fn font_panel(&mut self, ui: &mut egui::Ui) {
        let mut machine = self.doc.machine;
        ui.heading("Font");
        for (index, face) in fonts::all().iter().enumerate() {
            let name = RichText::new(face.name).family(egui::FontFamily::Name(face.name.into())).size(16.0);
            ui.radio_value(&mut machine.font, index, name);
        }
        ui.add_space(10.0);
        ui.label("Type size");
        let size = DragValue::new(&mut machine.size)
            .range(Machine::SIZES)
            .suffix(" pt")
            .update_while_editing(false);
        if ui.add(size).changed() {
            machine.pitch = Machine::pitch_for(machine.size);
        }
        ui.add_space(10.0);
        ui.label("Characters per inch");
        ui.horizontal_wrapped(|ui| {
            for n in Machine::PER_INCH {
                ui.radio_value(&mut machine.pitch, TWIPS_PER_INCH / n, n.to_string());
            }
        });
        ui.add_space(10.0);
        ui.weak("Applies to what you type next. Characters already on the page stay as they are.");
        ui.add_space(18.0);
        ui.collapsing("Font licenses", |ui| {
            for face in fonts::all().iter().filter(|f| !f.license.is_empty()) {
                ui.collapsing(face.name, |ui| ui.label(RichText::new(face.license).size(11.0)));
            }
        });
        self.doc.set_machine(machine);
    }

    fn type_panel(&mut self, ui: &mut egui::Ui) {
        let mut set = self.doc.settings;
        ui.heading("Type Settings");
        if self.doc.is_blank() {
            ui.weak("Type something to see these take effect.");
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (name, preset) in TypeSettings::PRESETS {
                ui.vertical(|ui| {
                    let width = self.example(ui, (name, 0), "Rag", preset, 1.08);
                    let button = egui::Button::new(name).selected(set == preset);
                    if ui.add_sized([width, 26.0], button).clicked() {
                        set = preset;
                    }
                });
            }
        });
        self.own_presets(ui, &mut set);
        ui.add_space(6.0);
        ui.label(
            RichText::new("Start from a preset, then adjust any layer below. The words under each \
                           slider show its lowest and highest setting.")
            .size(12.0),
        );
        for layer in LAYERS {
            ui.add_space(18.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(RichText::new(layer.title).strong().size(17.0));
            ui.label(RichText::new(layer.help).size(12.0));
            for setting in layer.settings {
                self.setting(ui, setting, &mut set);
            }
        }
        self.doc.set_settings(set);
    }

    /// The user's own presets, and a field to add one.
    fn own_presets(&mut self, ui: &mut egui::Ui, set: &mut TypeSettings) {
        let mut result = Ok(());
        ui.add_space(6.0);
        for preset in self.presets.list().to_vec() {
            let name = &preset.name;
            let picture = format!("preset {name}");
            ui.horizontal(|ui| {
                self.example(ui, (&picture, 0), "Rag", preset.settings, 0.6);
                let button = egui::Button::new(name).truncate().selected(*set == preset.settings);
                if ui.add_sized([200.0, 32.0], button).clicked() {
                    *set = preset.settings;
                    self.deleting = None;
                }
                let sure = self.deleting.as_ref() == Some(name);
                if ui.button(if sure { "Really?" } else { "Delete" }).clicked() {
                    if sure {
                        result = self.presets.delete(name);
                        self.examples.retain(|key, _| key.0 != picture);
                        self.deleting = None;
                    } else {
                        self.deleting = Some(name.clone());
                    }
                }
            });
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let field = egui::TextEdit::singleline(&mut self.preset_name)
                .hint_text("Name for these settings")
                .char_limit(LONGEST_NAME)
                .desired_width(200.0);
            let field = ui.add(field);
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let name = self.preset_name.trim().to_owned();
            let reserved = TypeSettings::PRESETS.iter().any(|p| p.0.eq_ignore_ascii_case(&name));
            let label = if self.presets.contains(&name) { "Replace preset" } else { "Save preset" };
            let usable = !name.is_empty() && !reserved;
            let clicked = ui
                .add_enabled(usable, egui::Button::new(label))
                .on_disabled_hover_text(if reserved { "That name is taken by a built-in preset." } else { "Type a name first." })
                .clicked();
            if usable && (clicked || entered) {
                result = self.presets.save(&name, *set);
                if result.is_ok() {
                    // Its picture may show what the name used to stand for.
                    let picture = format!("preset {name}");
                    self.examples.retain(|key, _| key.0 != picture);
                    self.message = format!("Saved the preset \u{201c}{name}\u{201d}.");
                    self.preset_name.clear();
                }
            }
        });
        if let Err(problem) = result {
            self.message = problem;
        }
    }

    fn setting(&mut self, ui: &mut egui::Ui, setting: &Setting, set: &mut TypeSettings) {
        ui.add_space(16.0);
        let label = ui.label(RichText::new(setting.label).strong());
        ui.label(RichText::new(setting.help).size(12.0));
        ui.add_space(4.0);
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = 270.0;
            let slider = Slider::new((setting.field)(set), 0.0..=1.0)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                .custom_parser(|text| {
                    let number = text.trim().trim_end_matches('%').trim();
                    number.parse::<f64>().ok().map(|v| v / 100.0)
                });
            ui.add(slider).labelled_by(label.id);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for value in [0.0, 1.0] {
                let mut example = setting.backdrop;
                *(setting.field)(&mut example) = value;
                self.example(ui, (setting.label, value as usize), setting.sample, example, EXAMPLE_SCALE);
            }
        });
    }

    /// Shows characters struck with the given settings, made by the same
    /// renderer as the sheet and slightly enlarged. Returns the width.
    fn example(
        &mut self,
        ui: &mut egui::Ui,
        key: (&str, usize),
        text: &str,
        set: TypeSettings,
        scale: f32,
    ) -> f32 {
        let font = self.doc.machine.font;
        let texture = self.examples.entry((key.0.to_owned(), key.1, font)).or_insert_with(|| {
            let sheet = sample(text, font, &set);
            let colours = palette(Paper::White.rgb());
            let pixels = sheet.paper.iter().map(|&v| {
                let [r, g, b] = colours[v as usize];
                Color32::from_rgb(r, g, b)
            });
            let resolution = [sheet.width as usize, sheet.height as usize];
            let image = ColorImage::new(resolution, pixels.collect());
            ui.ctx().load_texture("example", image, TextureOptions::LINEAR)
        });
        let [width, height] = texture.resolution();
        let size = vec2(width as f32, height as f32) * scale;
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        ui.painter().image(texture.id(), rect, whole, Color32::WHITE);
        let edge = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().rect_stroke(rect, 0.0, edge, egui::StrokeKind::Inside);
        size.x
    }

    fn document_panel(&mut self, ui: &mut egui::Ui) {
        let mut setup = self.doc.setup;
        ui.heading("Document Settings");
        ui.horizontal(|ui| {
            ui.label("Units");
            ui.radio_value(&mut self.metric, false, "Inches");
            ui.radio_value(&mut self.metric, true, "Millimetres");
        });

        group(ui, "Page size");
        let landscape = setup.width > setup.height;
        egui::ComboBox::from_label("Paper size").selected_text(setup.size_name()).show_ui(ui, |ui| {
            for (name, short, long) in PageSetup::SIZES {
                if ui.selectable_label(setup.size_name() == name, name).clicked() {
                    (setup.width, setup.height) = if landscape { (long, short) } else { (short, long) };
                }
            }
        });
        ui.horizontal(|ui| {
            for (wide, label) in [(false, "Portrait"), (true, "Landscape")] {
                if ui.radio(landscape == wide, label).clicked() && landscape != wide {
                    std::mem::swap(&mut setup.width, &mut setup.height);
                }
            }
        });
        let metric = self.metric;
        egui::Grid::new("page").num_columns(2).show(ui, |ui| {
            length(ui, "Width", &mut setup.width, metric);
            length(ui, "Height", &mut setup.height, metric);
        });

        group(ui, "Margins");
        egui::Grid::new("margins").num_columns(2).show(ui, |ui| {
            length(ui, "Left", &mut setup.left, metric);
            length(ui, "Right", &mut setup.right, metric);
            length(ui, "Top", &mut setup.top, metric);
            length(ui, "Bottom", &mut setup.bottom, metric);
        });

        group(ui, "Line spacing");
        ui.horizontal(|ui| {
            for (feed, label) in [(240, "Single"), (360, "1.5"), (480, "Double")] {
                ui.radio_value(&mut setup.line_feed, feed, label);
            }
        });

        group(ui, "At the right margin");
        ui.radio_value(&mut setup.auto_return, true, "Return by itself");
        ui.radio_value(&mut setup.auto_return, false, "Lock, like a typewriter");

        group(ui, "Paper");
        ui.horizontal(|ui| {
            for paper in Paper::ALL {
                ui.radio_value(&mut setup.paper, paper, format!("{paper:?}"));
            }
        });
        ui.weak("The paper colour is included in PDFs and images, but not sent to a printer.");
        self.doc.set_setup(setup);
    }

    fn ask(&mut self, ctx: &egui::Context) {
        let Some(next) = self.asking.clone() else { return };
        egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("Save your changes?");
            ui.label(format!("\u{201c}{}\u{201d} has changes that are not saved.", self.file_name()));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    self.asking = None;
                    self.after_save = Some(next.clone());
                    self.save(ctx, false);
                }
                if ui.button("Discard").clicked() {
                    self.asking = None;
                    self.proceed(ctx, next);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.asking = None;
                }
            });
        });
    }

    // ---- the sheet -------------------------------------------------------

    fn zoom_by(&mut self, factor: f32) {
        let current = match self.zoom {
            Zoom::Scale(scale) => scale,
            Zoom::Fit => self.shown_scale().unwrap_or(1.0),
        };
        self.zoom = Zoom::Scale((current * factor).clamp(0.25, 3.0));
        self.follow = true;
    }

    /// The scale last drawn at, where 1.0 is life size.
    fn shown_scale(&self) -> Option<f32> {
        let texture = self.texture.as_ref()?;
        let inches = self.doc.setup.width as f32 / TWIPS_PER_INCH as f32;
        Some(texture.resolution()[0] as f32 / inches / POINTS_PER_INCH)
    }

    /// Brings the sheet and its on-screen reduction up to date, redoing only
    /// what changed.
    fn refresh(&mut self, ctx: &egui::Context, size: [usize; 2]) {
        let page = self.doc.carriage.page;
        let changes = self.doc.take_changes();
        let tint = palette(self.doc.setup.paper.rgb()).map(|[r, g, b]| Color32::from_rgb(r, g, b));

        let mut touched: Option<Vec<PxRect>> = Some(Vec::new());
        match &mut self.sheet {
            Some((shown, sheet))
                if *shown == page && changes.len() <= MANY_CHANGES && !changes.contains(&Change::All) =>
            {
                // A removal means earlier strikes in this batch may be gone
                // again, so redraw surroundings from the final state.
                let disturbed = changes.iter().any(|c| matches!(c, Change::Disturbed(..)));
                for change in &changes {
                    let area = match change {
                        Change::Struck(p, s) if *p == page && !disturbed => sheet.strike(s, &self.doc),
                        Change::Struck(p, s) | Change::Disturbed(p, s) if *p == page => {
                            sheet.repair(s, &self.doc, page)
                        }
                        _ => None,
                    };
                    touched.as_mut().unwrap().extend(area);
                }
            }
            _ => {
                self.sheet = Some((page, Sheet::render(&self.doc, page)));
                touched = None;
            }
        }

        let sheet = &self.sheet.as_ref().unwrap().1;
        let picture = |part: PxRect| {
            let pixels = sheet.scaled(size[0], size[1], part);
            let resolution = [(part.x1 - part.x0) as usize, (part.y1 - part.y0) as usize];
            ColorImage::new(resolution, pixels.into_iter().map(|v| tint[v as usize]).collect())
        };
        let usable = self.tint == tint;
        match (&mut self.texture, touched) {
            (Some(texture), Some(areas)) if usable && texture.resolution() == size => {
                for area in areas {
                    if let Some(part) = sheet.scaled_area(size[0], size[1], area) {
                        let corner = [part.x0 as usize, part.y0 as usize];
                        texture.set_partial(corner, picture(part), TextureOptions::NEAREST);
                    }
                }
            }
            (texture, _) => {
                let all = PxRect { x0: 0, y0: 0, x1: size[0] as i32, y1: size[1] as i32 };
                match texture {
                    Some(texture) => texture.set(picture(all), TextureOptions::NEAREST),
                    None => {
                        *texture = Some(ctx.load_texture("sheet", picture(all), TextureOptions::NEAREST));
                    }
                }
            }
        }
        self.tint = tint;
    }

    fn desk(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let room = ui.available_size();
        let setup = self.doc.setup;
        let inches = vec2(setup.width as f32, setup.height as f32) / TWIPS_PER_INCH as f32;
        let pixels_per_point = ctx.pixels_per_point();
        let largest = ctx.input(|i| i.max_texture_side) as f32;

        let scale = match self.zoom {
            Zoom::Scale(scale) => scale * POINTS_PER_INCH,
            Zoom::Fit => {
                let free = room - Vec2::splat(DESK_MARGIN * 2.0);
                (free.x / inches.x).min(free.y / inches.y).max(16.0)
            }
        };
        // One texture pixel to one screen pixel, so the reduction stays crisp.
        let per_inch = (scale * pixels_per_point).min(largest / inches.max_elem());
        let pixels = (inches * per_inch).round().max(Vec2::splat(1.0));
        self.refresh(&ctx, [pixels.x as usize, pixels.y as usize]);

        let page_size = pixels / pixels_per_point;
        let desk_size = (page_size + Vec2::splat(DESK_MARGIN * 2.0)).max(room);
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            let (desk, response) = ui.allocate_exact_size(desk_size, Sense::click());
            let corner = desk.center() - page_size / 2.0;
            let corner = pos2(
                (corner.x * pixels_per_point).round() / pixels_per_point,
                (corner.y * pixels_per_point).round() / pixels_per_point,
            );
            let page = Rect::from_min_size(corner, page_size);
            let per_twip = page_size.x / setup.width as f32;
            let at = |x: i32, y: i32| page.min + vec2(x as f32, y as f32) * per_twip;

            if let Some(pointer) = response.interact_pointer_pos().filter(|_| response.clicked()) {
                let spot = (pointer - page.min) / per_twip;
                let (x, y) = (spot.x.round() as i32, spot.y.round() as i32);
                if ui.input(|i| i.modifiers.alt) {
                    self.doc.place(x, y);
                } else {
                    self.doc.place_snapped(x, y);
                }
                self.message.clear();
            }
            if response.contains_pointer() {
                let pinch = ui.input(|i| i.zoom_delta());
                if pinch != 1.0 {
                    self.zoom_by(pinch);
                }
            }
            if response.hover_pos().is_some_and(|p| page.contains(p)) {
                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            }

            let painter = ui.painter();
            painter.rect_filled(page.translate(vec2(2.0, 3.0)).expand(1.0), 1.0, Color32::from_black_alpha(70));
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            if let Some(texture) = &self.texture {
                painter.image(texture.id(), page, whole, Color32::WHITE);
            }

            // Margin stops and the carriage position sit on the desk beside
            // the sheet, so the sheet itself shows only what will print.
            let mark = Stroke::new(1.5, Color32::from_gray(200));
            for x in [setup.left, setup.width - setup.right] {
                let p = at(x, 0);
                painter.line_segment([p - vec2(0.0, 12.0), p - vec2(0.0, 4.0)], mark);
            }
            for y in [setup.top, setup.height - setup.bottom] {
                let p = at(0, y);
                painter.line_segment([p - vec2(12.0, 0.0), p - vec2(4.0, 0.0)], mark);
            }
            let Machine { size, pitch, .. } = self.doc.machine;
            let carriage = self.doc.carriage;
            let em = size * TWIPS_PER_POINT;
            let guide = Rect::from_min_max(
                at(carriage.x, carriage.y - em * 4 / 5),
                at(carriage.x + pitch, carriage.y + em / 4),
            );
            painter.rect_filled(guide, 0.0, CARRIAGE.gamma_multiply(0.12));
            painter.line_segment([guide.left_bottom(), guide.right_bottom()], Stroke::new(2.0, CARRIAGE));
            let (top, side) = (pos2(guide.center().x, page.top() - 3.0), pos2(page.left() - 3.0, at(0, carriage.y).y));
            for points in [
                vec![top, top + vec2(-5.0, -8.0), top + vec2(5.0, -8.0)],
                vec![side, side + vec2(-8.0, -5.0), side + vec2(-8.0, 5.0)],
            ] {
                painter.add(egui::Shape::convex_polygon(points, CARRIAGE, Stroke::NONE));
            }

            if std::mem::take(&mut self.follow) {
                ui.scroll_to_rect(guide.expand(40.0), None);
            }
        });
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.claim_keys(ctx, &mut raw_input.events);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        self.press_keys(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && self.doc.is_modified() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.asking = Some(Next::Close);
        }

        egui::Panel::top("menu").show(ui, |ui| {
            ui.add_space(4.0);
            self.menu(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.add_space(2.0);
            self.status(ui);
            ui.add_space(2.0);
        });
        if let Some(panel) = self.panel {
            let width = if panel == Panel::Type { 370.0 } else { 290.0 };
            egui::Panel::right("settings").exact_size(width).resizable(false).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.add_space(8.0);
                    match panel {
                        Panel::Font => self.font_panel(ui),
                        Panel::Type => self.type_panel(ui),
                        Panel::Document => self.document_panel(ui),
                    }
                    ui.add_space(12.0);
                });
            });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(DESK))
            .show(ui, |ui| self.desk(ui));
        self.ask(&ctx);

        let mark = if self.doc.is_modified() { "*" } else { "" };
        let title = format!("{}{mark} - TypeIt", self.file_name());
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

fn group(ui: &mut egui::Ui, title: &str) {
    ui.add_space(12.0);
    ui.strong(title);
}

/// A row in a two-column grid that edits a length held in twips.
fn length(ui: &mut egui::Ui, label: &str, twips: &mut i32, metric: bool) {
    let (unit, suffix, speed) = if metric { (1440.0 / 25.4, " mm", 0.5) } else { (1440.0, " in", 0.02) };
    ui.label(label);
    let mut shown = *twips as f64 / unit;
    let field = DragValue::new(&mut shown)
        .range(0.0..=24.0 * 1440.0 / unit)
        .speed(speed)
        .max_decimals(2)
        .suffix(suffix)
        .update_while_editing(false);
    if ui.add(field).changed() {
        *twips = (shown * unit).round() as i32;
    }
    ui.end_row();
}

fn with_extension(path: &Path, extension: &str) -> PathBuf {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)) {
        return path.to_owned();
    }
    // Append rather than replace: "Letter v1.2" is a name, not a type.
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{extension}"));
    path.with_file_name(name)
}

fn export_images(doc: &Document, path: &Path) -> Result<String, String> {
    let paths = export::png_paths(path, doc.pages().len());
    // The file dialog only asked about replacing the name it was given.
    if paths.len() > 1 && let Some(existing) = paths.iter().find(|p| p.exists()) {
        return Err(format!("{} already exists. Choose another name.", existing.display()));
    }
    for (page, path) in paths.iter().enumerate() {
        export::write_file(path, &export::png(doc, page)).map_err(|e| e.to_string())?;
    }
    Ok(match paths.as_slice() {
        [only] => format!("Exported {}.", only.display()),
        [first, .., last] => {
            let last = last.file_name().unwrap_or_default().to_string_lossy();
            format!("Exported {} to {last}.", first.display())
        }
        [] => String::new(),
    })
}

/// The interface uses the program's own typefaces too.
fn install_fonts(ctx: &egui::Context) {
    let mut definitions = egui::FontDefinitions::empty();
    for face in fonts::all() {
        let data = egui::FontData::from_static(ab_glyph::Font::font_data(&face.font));
        definitions.font_data.insert(face.name.into(), data.into());
        definitions.families.insert(egui::FontFamily::Name(face.name.into()), vec![face.name.into()]);
    }
    let mut names: Vec<String> = fonts::all().iter().map(|f| f.name.to_owned()).collect();
    // The first is used; the rest fill in characters it lacks.
    names.swap(0, fonts::default_index());
    definitions.families.insert(egui::FontFamily::Proportional, names.clone());
    definitions.families.insert(egui::FontFamily::Monospace, names);
    ctx.set_fonts(definitions);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    fn open() -> Harness<'static, App> {
        open_with(None)
    }

    /// Never uses the real presets of whoever runs the tests.
    fn open_with(presets: Option<PathBuf>) -> Harness<'static, App> {
        let mut harness = Harness::builder()
            .with_size(vec2(1000.0, 900.0))
            .with_max_steps(60)
            .with_theme(egui::Theme::Light)
            .wgpu()
            .build_eframe(|cc| App::new(&cc.egui_ctx, None, presets));
        harness.run();
        harness
    }

    /// Delivers keys the way the window does.
    fn send(harness: &mut Harness<'_, App>, events: Vec<Event>) {
        let ctx = harness.ctx.clone();
        let mut input = egui::RawInput { events, ..Default::default() };
        eframe::App::raw_input_hook(harness.state_mut(), &ctx, &mut input);
        for event in input.events {
            harness.event(event);
        }
        harness.run();
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    fn typed(text: &str) -> Vec<Event> {
        text.chars().map(|c| Event::Text(c.into())).collect()
    }

    /// Set TYPEIT_SHOTS to a folder to keep pictures of the tested windows.
    fn shot(harness: &mut Harness<'_, App>, name: &str) {
        if let Ok(folder) = std::env::var("TYPEIT_SHOTS") {
            harness.render().unwrap().save(format!("{folder}/{name}.png")).unwrap();
        }
    }

    #[test]
    fn keyboard_moves_and_types_like_a_typewriter() {
        let mut h = open();
        send(&mut h, typed("Hello"));
        send(&mut h, vec![key(Key::ArrowLeft, Modifiers::NONE), key(Key::ArrowUp, Modifiers::SHIFT)]);
        assert_eq!((h.state().doc.carriage.x, h.state().doc.carriage.y), (1440 + 4 * 144, 1560));
        send(&mut h, typed("2"));
        send(&mut h, vec![key(Key::Enter, Modifiers::NONE), key(Key::Tab, Modifiers::NONE)]);
        assert_eq!((h.state().doc.carriage.x, h.state().doc.carriage.y), (1440 + 5 * 144, 1800));
        assert_eq!(h.state().doc.pages()[0].len(), 6);
        send(&mut h, vec![key(Key::Z, Modifiers::COMMAND), key(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(h.state().doc.pages()[0].len(), 4);
    }

    #[test]
    fn the_screen_is_a_reduction_of_the_printed_sheet() {
        let mut h = open();
        send(&mut h, typed("What you see is what you get"));
        send(&mut h, vec![key(Key::Backspace, Modifiers::NONE), key(Key::Z, Modifiers::COMMAND)]);
        let app = h.state();
        assert!(app.sheet.as_ref().unwrap().1 == Sheet::render(&app.doc, 0));
    }

    #[test]
    fn clicking_the_sheet_moves_the_carriage_there() {
        let mut h = open();
        // The sheet is centred between the bars, so aim at its middle.
        let aim = pos2(500.0, 450.0);
        for pressed in [true, false] {
            h.event(Event::PointerMoved(aim));
            h.event(Event::PointerButton { pos: aim, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        h.run();
        let carriage = h.state().doc.carriage;
        assert!((carriage.x - 6120).abs() <= 200, "{carriage:?}");
        assert!((carriage.y - 7920).abs() <= 700, "{carriage:?}");
        assert_eq!((carriage.x - 1440) % 144, 0);
        send(&mut h, typed("middle"));
        assert_eq!(h.state().doc.pages()[0].len(), 6);
    }

    #[test]
    fn panels_open_and_typing_still_reaches_the_sheet() {
        let mut h = open();
        send(&mut h, typed("Dear Mr. Whitcombe,\n\nThe quick brown fox jumps over the lazy dog, and then types 1,250 words about it."));
        for (label, name) in [("Font", "font"), ("Type Settings", "type"), ("Document Settings", "document")] {
            h.get_by_label(label).click();
            h.run();
            let before = h.state().doc.pages()[0].len();
            send(&mut h, typed("x"));
            assert_eq!(h.state().doc.pages()[0].len(), before + 1);
            shot(&mut h, name);
        }
        h.set_size(vec2(1000.0, 2900.0));
        h.get_by_label("Type Settings").click();
        h.run();
        assert_eq!(h.state().doc.settings, TypeSettings::MEDIUM);
        h.get_by_label("Heavy").click();
        h.run();
        assert_eq!(h.state().doc.settings, TypeSettings::HEAVY);
        shot(&mut h, "type-whole");
        h.get_by_label("Document Settings").click();
        h.set_size(vec2(1000.0, 900.0));
        h.run();
        h.get_by_label("Landscape").click();
        h.get_by_label("Cream").click();
        h.run();
        assert_eq!(h.state().doc.setup.width, 15840);
        shot(&mut h, "landscape");
        h.get_by_label("Print").click();
        h.run();
        h.get_by_label("Save as PDF\u{2026}");
        shot(&mut h, "print");
    }

    #[test]
    fn slider_positions_can_be_named_reused_and_deleted() {
        let path = std::env::temp_dir().join(format!("typeit-named-{}.json", std::process::id()));
        let mut h = open_with(Some(path.clone()));
        h.set_size(vec2(1000.0, 900.0));
        h.get_by_label("Type Settings").click();
        h.run();
        let mine = TypeSettings { wear: 0.9, dryness: 0.7, ..TypeSettings::LIGHT };
        for (name, settings) in [("Mill office", mine), ("Grandmother's portable", TypeSettings::HEAVY)] {
            h.state_mut().doc.set_settings(settings);
            h.run();
            h.get_by_role(egui::accesskit::Role::TextInput).click();
            h.run();
            // Letters and Enter go to the name, not onto the sheet.
            send(&mut h, vec![Event::Text(name.into())]);
            send(&mut h, vec![key(Key::Enter, Modifiers::NONE)]);
        }
        assert!(h.state().doc.is_blank());
        assert_eq!(h.state().presets.list().len(), 2);
        h.get_by_label("Medium").click();
        h.run();
        send(&mut h, typed("Dear"));
        assert_eq!(h.state().doc.pages()[0].len(), 4);
        shot(&mut h, "presets");

        // A new window, as after a restart.
        let mut h = open_with(Some(path.clone()));
        h.get_by_label("Type Settings").click();
        h.run();
        h.get_by_label("Mill office").click();
        h.run();
        assert_eq!(h.state().doc.settings, mine);
        h.get_all_by_label("Delete").next().unwrap().click();
        h.run();
        assert_eq!(h.state().presets.list().len(), 2);
        h.get_by_label("Really?").click();
        h.run();
        assert!(!h.state().presets.contains("Mill office"));
        assert_eq!(h.state().doc.settings, mine);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn unsaved_work_is_never_discarded_silently() {
        let mut h = open();
        send(&mut h, typed("Draft"));
        send(&mut h, vec![key(Key::N, Modifiers::COMMAND)]);
        assert_eq!(h.state().asking, Some(Next::New));
        shot(&mut h, "ask");
        h.get_by_label("Cancel").click();
        h.run();
        assert!(!h.state().doc.is_blank());

        let path = std::env::temp_dir().join(format!("typeit-app-{}.typeit", std::process::id()));
        h.state_mut().path = Some(path.clone());
        send(&mut h, vec![key(Key::N, Modifiers::COMMAND)]);
        h.get_all_by_label("Save").last().unwrap().click();
        h.run();
        assert!(h.state().doc.is_blank() && h.state().asking.is_none());
        h.state_mut().load(&path);
        assert_eq!(h.state().doc.pages()[0].len(), 5);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn names_gain_an_extension_without_losing_dots() {
        assert_eq!(with_extension(Path::new("/a/v1.2"), "typeit"), Path::new("/a/v1.2.typeit"));
        assert_eq!(with_extension(Path::new("/a/b.PDF"), "pdf"), Path::new("/a/b.PDF"));
    }
}
