//! rvt-gui: one small window to see and change the settings of a Rapoo VT mouse.
//!
//! No network, no login, no telemetry, nothing running after the window closes.
//! It writes only backups (through the core) and `%LOCALAPPDATA%\rvt\gui.txt`.

#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

mod about_ui;
mod app;
mod backup_ui;
mod buttons_ui;
mod demo;
mod dpi_ui;
mod draft;
mod fonts;
mod gallery;
mod i18n;
mod icons;
mod labels;
mod macro_ui;
mod pages;
mod pair_ui;
mod performance_ui;
mod picker;
mod power_ui;
mod preferences_ui;
mod prefs;
mod profiles_ui;
mod render;
mod sensor_ui;
mod shot;
mod theme;
mod widgets;
mod window;
mod worker;

use app::App;
use eframe::egui::{self, Theme};
use i18n::{Lang, S};
use std::path::PathBuf;
use std::sync::mpsc;
use worker::{Cmd, Emit, Ev};

struct Args {
    demo: bool,
    screenshot: Option<PathBuf>,
    page: String,
    theme: String,
    lang: Option<String>,
    state: String,
    size: Option<String>,
    crop: Option<String>,
    zoom: usize,
    scale: f32,
    reduced_motion: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        demo: false,
        screenshot: None,
        page: "dpi".into(),
        theme: "dark".into(),
        lang: None,
        state: "normal".into(),
        size: None,
        crop: None,
        zoom: 1,
        scale: 1.0,
        reduced_motion: false,
    };
    let mut it = std::env::args_os().skip(1).map(|s| s.to_string_lossy().into_owned());
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--demo" => a.demo = true,
            "--screenshot" => a.screenshot = Some(PathBuf::from(value("--screenshot")?)),
            "--page" => a.page = value("--page")?,
            "--theme" => a.theme = value("--theme")?,
            "--lang" => a.lang = Some(value("--lang")?),
            "--state" => a.state = value("--state")?,
            "--size" => a.size = Some(value("--size")?),
            "--crop" => a.crop = Some(value("--crop")?),
            "--zoom" => a.zoom = value("--zoom")?.parse().ok().filter(|z| (1..=8).contains(z)).ok_or("--zoom needs 1 to 8")?,
            // Pixels per point, as at Windows display scaling 125 % (1.25) or 150 % (1.5).
            "--scale" => a.scale = value("--scale")?.parse().ok().filter(|s: &f32| (1.0..=3.0).contains(s)).ok_or("--scale needs 1 to 3")?,
            // As if Windows had its animation effects turned off.
            "--reduced-motion" => a.reduced_motion = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(a)
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("rvt-gui: {e}");
            std::process::exit(2);
        }
    };
    // Windows' own animation setting counts for the window only: a screenshot is the
    // same on every machine, and `--reduced-motion` asks for it explicitly.
    theme::motion::set_reduced(args.reduced_motion || (args.screenshot.is_none() && !prefs::animations_enabled()));
    if let Some(out) = args.screenshot.clone() {
        std::process::exit(screenshot(&args, out));
    }
    if let Err(e) = run_window(args.demo) {
        eprintln!("rvt-gui: {e}");
        std::process::exit(1);
    }
}

/// Screenshots exist only in demo mode: they never touch a real mouse.
fn screenshot(args: &Args, out: PathBuf) -> i32 {
    if !args.demo {
        eprintln!("rvt-gui: --screenshot needs --demo");
        return 2;
    }
    let target = if args.page == "gallery" {
        match gallery::Sheet::from_name(&args.state) {
            Some(s) => shot::Target::Gallery(s),
            None => {
                eprintln!("rvt-gui: unknown gallery sheet {} (one of: {})", args.state, gallery::Sheet::NAMES.join(", "));
                return 2;
            }
        }
    } else {
        match shot::page_from(&args.page) {
            Some(p) => shot::Target::Page(p),
            None => {
                eprintln!("rvt-gui: unknown page {}", args.page);
                return 2;
            }
        }
    };
    // The gallery's sheets are taller than the window: each fits in 940 x 1000.
    let default_size = if matches!(target, shot::Target::Gallery(_)) { gallery::SIZE } else { shot::SIZE };
    let size = match args.size.as_deref().map(shot::size_from) {
        None => default_size,
        Some(Some(s)) => s,
        Some(None) => {
            eprintln!("rvt-gui: --size needs WxH, for example 820x560");
            return 2;
        }
    };
    let crop = match args.crop.as_deref().map(shot::crop_from) {
        None => None,
        Some(Some(c)) => Some(c),
        Some(None) => {
            eprintln!("rvt-gui: --crop needs X,Y,W,H");
            return 2;
        }
    };
    let theme = match args.theme.as_str() {
        "dark" => Theme::Dark,
        "light" => Theme::Light,
        other => {
            eprintln!("rvt-gui: unknown theme {other}");
            return 2;
        }
    };
    let lang = match args.lang.as_deref() {
        None => Lang::Pt,
        Some(l) => match Lang::from_code(l) {
            Some(l) => l,
            None => {
                eprintln!("rvt-gui: unknown language {l}");
                return 2;
            }
        },
    };
    if matches!(target, shot::Target::Page(_)) && !shot::state_known(&args.state) {
        eprintln!("rvt-gui: unknown state {} (one of: {})", args.state, shot::state_names().join(", "));
        return 2;
    }
    let a = shot::ShotArgs { out, target, theme, lang, state: args.state.clone(), size, crop, zoom: args.zoom, scale: args.scale };
    match shot::run(&a) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("rvt-gui: {e}");
            1
        }
    }
}

/// The worker thread owns the device; the window only sends commands. When the
/// thread ends (or panics, in a build that unwinds), its sender drops and the window
/// sees the channel close.
fn spawn_worker(
    ctx: egui::Context,
    demo_mode: bool,
) -> Result<(mpsc::Sender<Cmd>, mpsc::Receiver<Ev>, std::thread::JoinHandle<()>), String> {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    let join = std::thread::Builder::new()
        .name("rvt-worker".into())
        .spawn(move || {
            let emit: Emit = Box::new(move |e| {
                let _ = ev_tx.send(e);
                ctx.request_repaint();
            });
            let mut w = if demo_mode { demo::worker(|_| {}, emit) } else { real_worker(emit) };
            w.utc_offset_lookup = prefs::utc_offset_minutes;
            w.run(cmd_rx);
        })
        .map_err(|e| format!("cannot start the worker thread: {e}"))?;
    Ok((cmd_tx, ev_rx, join))
}

#[cfg(windows)]
fn real_worker(emit: Emit) -> worker::Worker {
    use rvt::hid_windows;
    let opener: worker::Opener = Box::new(|| {
        let (t, usb_pid) = hid_windows::open(None)?;
        Ok(worker::Opened { transport: Box::new(t), usb_pid })
    });
    let mut w = worker::Worker::new(
        opener,
        Box::new(hid_windows::vendor_app_running),
        worker::BackupStore::Disk(rvt::backup::default_dir()),
        emit,
    );
    // The receiver's own channel, for its status and for pairing: opened only when
    // asked, and only when exactly one receiver is attached.
    w.receiver_opener = Some(Box::new(|| {
        let r = hid_windows::open_receiver()?;
        Ok(Box::new(r) as Box<dyn rvt::pairing::ReceiverPort>)
    }));
    w
}

#[cfg(not(windows))]
fn real_worker(emit: Emit) -> worker::Worker {
    let opener: worker::Opener = Box::new(|| Err(rvt::error::Error::NoDevice("rvt only supports Windows".into())));
    worker::Worker::new(opener, Box::new(|| false), worker::BackupStore::Disk(rvt::backup::default_dir()), emit)
}

/// A plain 32 x 32 window icon (a white mouse outline on the accent, like the device
/// tile), so eframe does not decode its own logo at start-up.
fn icon() -> egui::IconData {
    let (bg, fg) = (theme::LIGHT.accent, theme::LIGHT.on_accent);
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    let inside_round = |x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        // max/min rather than clamp: when r is half the width the two bounds can
        // cross by one float step (12.2 + 3.8 > 19.8 - 3.8), and clamp panics on that.
        let cx = x.max(x0 + r).min(x1 - r);
        let cy = y.max(y0 + r).min(y1 - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r && x >= x0 && x <= x1 && y >= y0 && y <= y1
    };
    for py in 0..32 {
        for px in 0..32 {
            let (mut cov_bg, mut cov_fg) = (0.0f32, 0.0f32);
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = px as f32 + (sx as f32 + 0.5) / 4.0;
                    let y = py as f32 + (sy as f32 + 0.5) / 4.0;
                    if inside_round(x, y, 1.0, 1.0, 31.0, 31.0, 7.0) {
                        cov_bg += 1.0 / 16.0;
                        let outer = inside_round(x, y, 10.0, 6.0, 22.0, 26.0, 6.0);
                        let inner = inside_round(x, y, 12.2, 8.2, 19.8, 23.8, 3.8);
                        let wheel = (x - 16.0).abs() < 1.0 && (8.5..13.0).contains(&y);
                        if (outer && !inner) || wheel {
                            cov_fg += 1.0 / 16.0;
                        }
                    }
                }
            }
            let mix = |b: u8, f: u8| (f32::from(b) * (cov_bg - cov_fg) / cov_bg.max(1e-6) + f32::from(f) * cov_fg / cov_bg.max(1e-6)) as u8;
            rgba.extend_from_slice(&[mix(bg.r(), fg.r()), mix(bg.g(), fg.g()), mix(bg.b(), fg.b()), (cov_bg * 255.0) as u8]);
        }
    }
    egui::IconData { rgba, width: 32, height: 32 }
}

fn run_window(demo_mode: bool) -> Result<(), String> {
    let saved = prefs::load();
    let lang = saved.lang.unwrap_or_else(prefs::detect_lang);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(lang.tr(S::WindowTitle))
            .with_app_id("rvt")
            // The size it had last time, at least the minimum; eframe fits it to the
            // monitor when it opens.
            .with_inner_size(saved.window_size())
            .with_min_inner_size(theme::WINDOW_MIN_SIZE)
            .with_clamp_size_to_monitor_size(true)
            .with_icon(std::sync::Arc::new(icon())),
        renderer: eframe::Renderer::Glow,
        centered: true,
        persist_window: false,
        clipboard_shortcuts: false,
        ..Default::default()
    };
    eframe::run_native(
        "rvt",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            fonts::install(&ctx);
            window::configure(&ctx);
            theme::apply(&ctx, &theme::DARK);
            theme::apply(&ctx, &theme::LIGHT);
            ctx.set_theme(app::theme_preference(saved.theme));
            let theme = ctx.theme();
            window::tint_title_bar(cc, theme::Tokens::for_theme(theme));
            let backup_folder = (!demo_mode).then(|| rvt::backup::default_dir().display().to_string());
            let mut a = App::new(lang, saved, demo_mode, backup_folder);
            a.start_worker(Box::new(move || spawn_worker(ctx.clone(), demo_mode)));
            Ok(Box::new(window::Window::new(a, Some(theme))))
        }),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    /// The icon is only drawn when a real window opens, which no other test does.
    #[test]
    fn the_window_icon_draws_without_panicking() {
        let icon = super::icon();
        assert_eq!((icon.width, icon.height), (32, 32));
        assert_eq!(icon.rgba.len(), 32 * 32 * 4);
        // Opaque in the middle, transparent in the corner outside the rounded square.
        assert_eq!(icon.rgba[(16 * 32 + 4) * 4 + 3], 255);
        assert_eq!(icon.rgba[3], 0);
    }
}
