//! AVA's desktop program.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::{Command, ExitCode};
use std::time::Instant;

use ava_app::app::Ava;
use eframe::egui::ViewportBuilder;

/// Set by AVA when it restarts itself to draw with OpenGL.
const GRAPHICS: &str = "AVA_GRAPHICS";

const HELP: &str = "\
AVA turns verbal autopsy data into causes of death. Start it without options to open its window.

  --example            open the window with the built-in example
  --self-test [FILE]   check without a window that this copy works, and write the answer to FILE
  --version            say which version this is
  --help               say this

https://verbalautopsy.org";

fn main() -> ExitCode {
    let started = Instant::now();
    match std::env::args().nth(1).as_deref() {
        Some("--self-test") => return self_test(),
        Some("--version" | "-V") => {
            println!("AVA {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let gl = std::env::var(GRAPHICS).is_ok_and(|v| v == "gl");
    match run(gl, started) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if !gl => {
            // Restarting is safer than a second try here: the first may have left the graphics
            // driver half set up.
            eprintln!("AVA could not start its graphics ({e}); trying OpenGL.");
            let again = std::env::current_exe().and_then(|me| {
                Command::new(me)
                    .args(std::env::args_os().skip(1))
                    .env(GRAPHICS, "gl")
                    .status()
            });
            match again {
                Ok(status) if status.success() => ExitCode::SUCCESS,
                _ => no_graphics(&e.to_string()),
            }
        }
        Err(e) => {
            eprintln!("AVA could not start with OpenGL either: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(gl: bool, started: Instant) -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).ok();
    let mut viewport = ViewportBuilder::default()
        .with_title("AVA")
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([760.0, 480.0]);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: if gl {
            eframe::Renderer::Glow
        } else {
            eframe::Renderer::Wgpu
        },
        ..Default::default()
    };
    let timed = std::env::var_os("AVA_TIMING").map(|_| started);
    eframe::run_native(
        "AVA",
        options,
        Box::new(move |cc| {
            #[cfg(target_os = "macos")]
            ava_app::mac::quit_asks();
            let mut app = Ava::new(&cc.egui_ctx, if gl { "OpenGL" } else { "the GPU" }, timed);
            if std::env::args().nth(1).as_deref() == Some("--example") {
                app.use_example(&cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
}

fn no_graphics(problem: &str) -> ExitCode {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("AVA cannot open its window")
        .set_description(format!(
            "This computer's graphics driver did not let AVA draw its window. Updating the driver may help.\n\n{problem}"
        ))
        .show();
    ExitCode::FAILURE
}

/// Checks, without a window, that this download works on this computer. Says so on the screen, and
/// in a file if one is named: a Windows program with a window has no screen output.
fn self_test() -> ExitCode {
    let (text, code) = match ava_app::selftest::check() {
        Ok(text) => (text, ExitCode::SUCCESS),
        Err(why) => (why, ExitCode::FAILURE),
    };
    println!("{text}");
    match std::env::args_os().nth(2) {
        Some(file) if std::fs::write(&file, &text).is_err() => ExitCode::FAILURE,
        _ => code,
    }
}
