// SPDX-License-Identifier: GPL-3.0-or-later
//! The window.
//!
//! One screen: the address and state at the top, the settings in the middle,
//! Start and Stop, and a log of what the program did. It follows the
//! chosen palette, Dusk by default, and uses JetBrains Mono when it is
//! installed, like the VeilVoice window.
//!
//! The site runs on a worker thread, so the window never waits on git, the
//! network or the server. When the worker needs a yes or no, such as before
//! the git fetch, it sends the question here and waits; the window shows it
//! as a dialogue over everything else.

use crate::ask::{Ask, Question};
use crate::palette::{self, Palette};
use crate::run::{self, Options};
use crate::server::Stopped;
use crate::settings::{MAX_IDLE_HOURS, MIN_PORT, Settings};
use egui::{Color32, RichText, Stroke};
use std::sync::mpsc;
use std::thread::JoinHandle;

/// Open the window and return when it closes.
pub fn run() -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("veilvoice.dev on this computer")
            .with_inner_size([560.0, 640.0])
            .with_min_inner_size([440.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "veilvoice-host",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
    .map_err(|e| e.to_string())
}

/// What the worker tells the window.
enum Event {
    Log(String),
    Ask(Question, mpsc::SyncSender<bool>),
    Serving(String),
    Done(Result<Stopped, String>),
}

/// Answers questions by asking the window.
struct WindowAsk {
    events: mpsc::Sender<Event>,
    ctx: egui::Context,
}

impl Ask for WindowAsk {
    fn ask(&self, question: &Question) -> bool {
        let (reply, answer) = mpsc::sync_channel(1);
        if self
            .events
            .send(Event::Ask(question.clone(), reply))
            .is_err()
        {
            return false;
        }
        self.ctx.request_repaint();
        // A closed window drops the reply sender, which reads as a no.
        answer.recv().unwrap_or(false)
    }
}

/// Where the site is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Stopped,
    Starting,
    Serving(String),
}

struct App {
    settings: Settings,
    palettes: Vec<Palette>,
    applied: Option<String>,
    state: State,
    log: Vec<String>,
    events: Option<mpsc::Receiver<Event>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    pending: Option<(Question, mpsc::SyncSender<bool>)>,
    worker: Option<JoinHandle<()>>,
}

/// The most log lines kept.
const LOG_LINES: usize = 200;

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let (palettes, problems) = palette::all(crate::settings::palette_folder().as_deref());
        install_fonts(ctx);
        let mut log: Vec<String> = problems
            .into_iter()
            .map(|p| format!("Skipped a palette file: {p}"))
            .collect();
        log.push("Ready. Start checks for the latest release first.".to_owned());
        Self {
            settings: Settings::load(),
            palettes,
            applied: None,
            state: State::Stopped,
            log,
            events: None,
            stop: None,
            pending: None,
            worker: None,
        }
    }

    fn palette(&self) -> &Palette {
        palette::pick(&self.palettes, &self.settings.theme)
    }

    fn note(&mut self, line: String) {
        self.log.push(line);
        if self.log.len() > LOG_LINES {
            let extra = self.log.len() - LOG_LINES;
            self.log.drain(..extra);
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let (events, receiver) = mpsc::channel();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let options = Options::from_settings(&self.settings);
        let ctx = ctx.clone();
        self.worker = Some(std::thread::spawn(move || {
            let ask = WindowAsk {
                events: events.clone(),
                ctx: ctx.clone(),
            };
            let send = |event: Event| {
                let _ = events.send(event);
                ctx.request_repaint();
            };
            let result = run::start(
                &options,
                &ask,
                &mut |line| send(Event::Log(line.to_owned())),
                &mut |url| send(Event::Serving(url.to_owned())),
                async move {
                    let _ = stopped.await;
                },
            );
            send(Event::Done(result));
        }));
        self.events = Some(receiver);
        self.stop = Some(stop);
        self.state = State::Starting;
        self.note(String::new());
    }

    fn drain(&mut self) {
        let Some(receiver) = &self.events else {
            return;
        };
        let incoming: Vec<Event> = receiver.try_iter().collect();
        for event in incoming {
            match event {
                Event::Log(line) => self.note(line),
                Event::Ask(question, reply) => self.pending = Some((question, reply)),
                Event::Serving(url) => {
                    self.note(format!("Serving at {url}"));
                    self.state = State::Serving(url);
                }
                Event::Done(result) => {
                    let idle = self.settings.idle_limit();
                    self.note(match result {
                        Ok(stopped) => run::stopped_message(stopped, idle),
                        Err(e) => format!("Did not start: {e}"),
                    });
                    self.state = State::Stopped;
                    self.stop = None;
                    self.events = None;
                    if let Some(worker) = self.worker.take() {
                        let _ = worker.join();
                    }
                }
            }
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.applied.as_deref() == Some(self.settings.theme.as_str()) {
            return;
        }
        let palette = self.palette().clone();
        apply(ctx, &palette);
        self.applied = Some(self.settings.theme.clone());
    }

    fn save(&mut self) {
        if let Err(e) = self.settings.save() {
            self.note(format!("Could not save the settings: {e}"));
        }
    }

    /// The yes-or-no dialogue for the worker's current question, if any.
    fn ask_dialogue(&mut self, ctx: &egui::Context, p: &Palette) {
        let accent = p.get("accent").colour();
        if let Some((question, _)) = &self.pending {
            let question = question.clone();
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("veilvoice-host-ask"))
                .frame(
                    egui::Frame::new()
                        .fill(p.get("bg-soft").colour())
                        .stroke(Stroke::new(1.0, p.get("border").colour()))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(20, 16)),
                )
                .show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(RichText::new(&question.action).strong().color(accent));
                    ui.add_space(6.0);
                    ui.label(format!("Why: {}", question.why));
                    ui.label(format!("You get: {}", question.gives));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Allow").clicked() {
                            answer = Some(true);
                        }
                        if ui.button("Don't allow").clicked() {
                            answer = Some(false);
                        }
                    });
                });
            if let Some(yes) = answer
                && let Some((question, reply)) = self.pending.take()
            {
                self.note(format!(
                    "{}: {}",
                    question.action,
                    if yes { "allowed" } else { "not allowed" }
                ));
                let _ = reply.send(yes);
            }
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let idle_now = matches!(self.state, State::Stopped);
        let mut changed = false;
        ui.add_enabled_ui(idle_now, |ui| {
            egui::Grid::new("settings")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Port");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.settings.port)
                                .range(MIN_PORT..=u16::MAX),
                        )
                        .changed();
                    ui.end_row();

                    ui.label("Share on my network");
                    changed |= ui
                        .checkbox(&mut self.settings.lan, "other devices can open it")
                        .changed();
                    ui.end_row();

                    ui.label("Turn off when idle");
                    ui.horizontal(|ui| {
                        let mut on = self.settings.idle_hours > 0;
                        if ui.checkbox(&mut on, "after").changed() {
                            self.settings.idle_hours = if on { crate::IDLE_HOURS } else { 0 };
                            changed = true;
                        }
                        ui.add_enabled_ui(on, |ui| {
                            let mut hours = self.settings.idle_hours.max(1);
                            if ui
                                .add(
                                    egui::DragValue::new(&mut hours)
                                        .range(1..=MAX_IDLE_HOURS)
                                        .suffix(" h"),
                                )
                                .changed()
                            {
                                self.settings.idle_hours = hours;
                                changed = true;
                            }
                        });
                    });
                    ui.end_row();

                    ui.label("Open in my browser");
                    changed |= ui
                        .checkbox(&mut self.settings.open_browser, "when it starts")
                        .changed();
                    ui.end_row();
                });
        });
        ui.horizontal(|ui| {
            ui.label("Colours");
            let current = p.name.clone();
            egui::ComboBox::from_id_salt("colours")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for option in &self.palettes {
                        changed |= ui
                            .selectable_value(
                                &mut self.settings.theme,
                                option.id.clone(),
                                &option.name,
                            )
                            .changed();
                    }
                });
        });
        if changed {
            self.save();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.drain();
        self.apply_theme(&ctx);
        let p = self.palette().clone();
        let accent = p.get("accent").colour();
        let muted = p.get("muted").colour();

        egui::Panel::top("title").show(root, |ui| {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("veilvoice.dev").heading().color(accent));
                ui.label(
                    RichText::new(format!("veilvoice-host {}", crate::VERSION))
                        .small()
                        .color(muted),
                );
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(root, |ui| {
            ui.add_space(6.0);
            let (dot, text) = match &self.state {
                State::Stopped => (p.get("muted").colour(), "Stopped".to_owned()),
                State::Starting => (p.get("warn").colour(), "Checking the release".to_owned()),
                State::Serving(url) => (p.get("ok").colour(), format!("Serving at {url}")),
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new("●").color(dot));
                ui.label(RichText::new(text).strong());
            });
            if let State::Serving(url) = &self.state {
                ui.hyperlink_to("Open the site", url);
            }
            ui.add_space(10.0);
            self.controls(ui, &p);
            ui.add_space(12.0);

            ui.horizontal(|ui| {
                let busy = self.pending.is_some();
                match self.state {
                    State::Stopped => {
                        if ui
                            .add(egui::Button::new(RichText::new("Start").strong()))
                            .clicked()
                        {
                            self.start(&ctx);
                        }
                    }
                    State::Starting | State::Serving(_) => {
                        if ui.add_enabled(!busy, egui::Button::new("Stop")).clicked()
                            && let Some(stop) = self.stop.take()
                        {
                            let _ = stop.send(());
                        }
                    }
                }
            });

            ui.add_space(12.0);
            ui.label(RichText::new("What happened").color(muted));
            egui::Frame::new()
                .fill(p.get("bg-inset").colour())
                .stroke(Stroke::new(1.0, p.get("border").colour()))
                .corner_radius(4)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &self.log {
                                ui.label(RichText::new(line).monospace().size(12.0));
                            }
                        });
                });
        });

        self.ask_dialogue(&ctx, &p);
    }

    /// Closing the window stops the site and waits for it, so the firewall
    /// rule is removed before the program ends.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Dropping the receiver first means any question the worker asks
        // from now on fails at once and counts as no, so the join below
        // cannot wait on a window that has gone.
        self.pending = None;
        self.events = None;
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Colour the window from a palette.
fn apply(ctx: &egui::Context, p: &Palette) {
    let colour = |t: &str| p.get(t).colour();
    let mut visuals = if p.light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.override_text_color = Some(colour("fg"));
    visuals.panel_fill = colour("bg");
    visuals.window_fill = colour("bg-soft");
    visuals.extreme_bg_color = colour("bg-inset");
    visuals.faint_bg_color = colour("bg-inset");
    visuals.window_stroke = Stroke::new(1.0, colour("border"));
    visuals.selection.bg_fill = colour("accent").gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0, colour("accent"));
    visuals.hyperlink_color = colour("cyan");
    let hover = blend(colour("bg-soft"), colour("border"));
    for (widget, fill) in [
        (&mut visuals.widgets.noninteractive, colour("bg")),
        (&mut visuals.widgets.inactive, colour("bg-soft")),
        (&mut visuals.widgets.hovered, hover),
        (&mut visuals.widgets.active, hover),
        (&mut visuals.widgets.open, colour("bg-soft")),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.corner_radius = egui::CornerRadius::same(4);
        widget.bg_stroke = Stroke::new(1.0, colour("border"));
        widget.fg_stroke = Stroke::new(1.0, colour("fg"));
    }
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, colour("accent"));
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, colour("accent"));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, colour("muted"));
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
    });
}

/// Halfway between two colours.
fn blend(a: Color32, b: Color32) -> Color32 {
    let mid = |x: u8, y: u8| u8::try_from(u16::midpoint(u16::from(x), u16::from(y))).unwrap_or(x);
    Color32::from_rgb(mid(a.r(), b.r()), mid(a.g(), b.g()), mid(a.b(), b.b()))
}

/// Places JetBrains Mono is usually installed, the same list VeilVoice uses.
fn font_paths() -> Vec<std::path::PathBuf> {
    let mut paths: Vec<std::path::PathBuf> = [
        r"C:\Windows\Fonts\JetBrainsMono-Regular.ttf",
        "/Library/Fonts/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf",
    ]
    .iter()
    .map(std::path::PathBuf::from)
    .collect();
    if let Some(home) = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
    {
        paths.push(home.join(".local/share/fonts/JetBrainsMono-Regular.ttf"));
        paths.push(home.join("AppData/Local/Microsoft/Windows/Fonts/JetBrainsMono-Regular.ttf"));
        paths.push(home.join("Library/Fonts/JetBrainsMono-Regular.ttf"));
    }
    paths
}

/// Use JetBrains Mono for everything if it is installed.
fn install_fonts(ctx: &egui::Context) {
    for path in font_paths() {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "jetbrains".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        for family in [egui::FontFamily::Monospace, egui::FontFamily::Proportional] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "jetbrains".to_owned());
        }
        ctx.set_fonts(fonts);
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending_lands_between_the_two_colours() {
        assert_eq!(
            blend(
                Color32::from_rgb(0, 100, 200),
                Color32::from_rgb(100, 200, 255)
            ),
            Color32::from_rgb(50, 150, 227)
        );
    }

    #[test]
    fn every_built_in_palette_can_be_applied() {
        let ctx = egui::Context::default();
        for p in palette::built_in() {
            apply(&ctx, &p);
            let fill = ctx.global_style().visuals.panel_fill;
            assert_eq!(fill, p.get("bg").colour(), "{}", p.id);
        }
    }

    #[test]
    fn a_closed_window_answers_no() {
        let (events, receiver) = mpsc::channel();
        drop(receiver);
        let ask = WindowAsk {
            events,
            ctx: egui::Context::default(),
        };
        let question = Question {
            action: String::new(),
            why: String::new(),
            gives: String::new(),
        };
        assert!(!ask.ask(&question));
    }
}
