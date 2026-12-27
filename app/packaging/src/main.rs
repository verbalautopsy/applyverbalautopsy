//! Makes the files people download, for the system it runs on:
//!
//! ```text
//! cargo run -p ava-package                 # build, test, package into dist/
//! cargo run -p ava-package -- --target x86_64-apple-darwin
//! cargo run -p ava-package -- notices      # write the notices of the libraries again
//! ```
//!
//! macOS: a `.dmg`. Signed if `APPLE_SIGN_IDENTITY` names a certificate; notarised if a login is
//! given too (`APPLE_ID`, `APPLE_APP_PASSWORD` and `APPLE_TEAM_ID`, or the keychain profile
//! `AVA_NOTARY_PROFILE`). Windows: a setup program and a `.zip`, not signed. Linux: a `.tar.gz`,
//! and an AppImage if `APPIMAGETOOL` names that program (and `APPIMAGE_RUNTIME` the part that starts it).

mod linux;
mod macos;
mod notices;
mod windows;

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use sha2::{Digest, Sha256};

pub type Outcome<T> = Result<T, String>;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What a package is made from.
pub struct Job {
    pub root: PathBuf,
    /// The compiled program.
    pub program: PathBuf,
    /// Where the downloads go.
    pub dist: PathBuf,
    /// A folder for unfinished work, empty at the start.
    pub work: PathBuf,
    /// The processor, as the file names say it.
    pub arch: &'static str,
}

impl Job {
    pub fn file(&self, system: &str, ending: &str) -> PathBuf {
        let name = format!("AVA-{VERSION}-{system}-{}{ending}", self.arch);
        self.dist.join(name)
    }

    /// The texts every download carries: how to install, the licence, the notices.
    pub fn texts(&self) -> [(PathBuf, &'static str); 4] {
        [
            (self.notice(), "NOTICE.txt"),
            (self.root.join("packaging/READ-ME.txt"), "READ-ME.txt"),
            (self.root.join("LICENSE"), "LICENCE.txt"),
            (self.root.join(notices::FILE), "THIRD-PARTY-NOTICES.txt"),
        ]
    }

    /// Whose work AVA builds on. In the public repository it is in the program's own folder.
    fn notice(&self) -> PathBuf {
        let public = self.root.join("NOTICE");
        if public.exists() {
            public
        } else {
            self.root.join("release/app/NOTICE")
        }
    }

    pub fn put_texts(&self, folder: &Path) -> Outcome<()> {
        for (from, name) in self.texts() {
            copy(&from, &folder.join(name))?;
        }
        Ok(())
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        [] => package(None),
        ["--target", target] => package(Some(target)),
        ["notices"] => notices::write(&root()),
        _ => Err("use: [--target <target>] | notices".to_owned()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("\nNo package: {why}");
            ExitCode::FAILURE
        }
    }
}

fn root() -> PathBuf {
    let here = env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    let here = here.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    here.parent().map(Path::to_path_buf).unwrap_or(here)
}

fn package(target: Option<&str>) -> Outcome<()> {
    let root = root();
    let folder = env::var_os("CARGO_TARGET_DIR").map_or("target".into(), PathBuf::from);
    let out = root.join(folder);
    let mut build = Command::new("cargo");
    build.args(["build", "--release", "--locked", "-p", "ava-app"]);
    build.env("MACOSX_DEPLOYMENT_TARGET", macos::OLDEST);
    // The libraries' own build programs run here.
    without_login(&mut build);
    let host = output(Command::new("rustc").arg("-vV"))?;
    let host = host.lines().find_map(|l| l.strip_prefix("host: "));
    let to = target.or(host).ok_or("rustc names no system")?;
    build.args(["--config", &without_places(to, &root)]);
    let mut made = out.clone();
    if let Some(t) = target {
        build.args(["--target", t]);
        made.push(t);
    }
    run(build.current_dir(&root))?;
    let program = made
        .join("release")
        .join(format!("AVA{}", env::consts::EXE_SUFFIX));
    self_test(&program)?;

    let arch = match target.map_or(env::consts::ARCH, |t| t.split('-').next().unwrap_or(t)) {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => return Err(format!("AVA is not packaged for {other}")),
    };
    let work = out.join("package");
    if work.exists() {
        fs::remove_dir_all(&work).map_err(|e| told(&work, &e))?;
    }
    let dist = root.join("dist");
    make_folder(&work)?;
    make_folder(&dist)?;
    let job = Job {
        root,
        program,
        dist,
        work,
        arch,
    };
    let files = match env::consts::OS {
        "macos" => macos::package(&job)?,
        "windows" => windows::package(&job)?,
        "linux" => linux::package(&job)?,
        other => return Err(format!("AVA is not packaged for {other}")),
    };
    for f in files {
        let bytes = fs::read(&f).map_err(|e| told(&f, &e))?;
        let sum: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let size = bytes.len() as f64 / 1e6;
        println!("{sum}  {}  ({size:.1} MB)", f.display());
    }
    Ok(())
}

/// Rust keeps the names of the source files in a program. This setting of cargo's leaves out where
/// on the builder's computer they are. (`RUSTFLAGS` would drop the flags in `.cargo/config.toml`.)
fn without_places(target: &str, root: &Path) -> String {
    let home = env::home_dir().unwrap_or_default();
    let flags = [(home.as_path(), "/build"), (root, "/ava")].map(|(from, to)| {
        format!(
            "{:?}",
            format!("--remap-path-prefix={}={to}", from.display())
        )
    });
    format!("target.{target}.rustflags=[{}]", flags.join(","))
}

/// Only the notary service needs the login: no other program is given it.
fn without_login(c: &mut Command) {
    for (_, name) in macos::LOGIN {
        c.env_remove(name);
    }
}

/// The program runs both methods on its example, without a window, and compares the results with
/// those expected.
pub fn self_test(program: &Path) -> Outcome<()> {
    let mut test = Command::new(program);
    without_login(test.arg("--self-test"));
    run(&mut test)
}

/// Runs a program and shows what it prints.
pub fn run(c: &mut Command) -> Outcome<()> {
    let name = c.get_program().to_string_lossy().into_owned();
    match c.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{name}: {s}")),
        Err(e) => Err(format!("{name}: {e}")),
    }
}

/// What a program prints, both streams together.
pub fn output(c: &mut Command) -> Outcome<String> {
    let name = c.get_program().to_string_lossy().into_owned();
    let o = c.output().map_err(|e| format!("{name}: {e}"))?;
    let both = [o.stdout, o.stderr].concat();
    let text = String::from_utf8_lossy(&both).into_owned();
    match o.status.success() {
        true => Ok(text),
        false => Err(format!("{name}: {}\n{text}", o.status)),
    }
}

pub fn told(path: &Path, e: &std::io::Error) -> String {
    format!("{}: {e}", path.display())
}

pub fn copy(from: &Path, to: &Path) -> Outcome<()> {
    fs::copy(from, to).map(|_| ()).map_err(|e| told(from, &e))
}

pub fn make_folder(path: &Path) -> Outcome<()> {
    fs::create_dir_all(path).map_err(|e| told(path, &e))
}

pub fn write(path: &Path, text: impl AsRef<[u8]>) -> Outcome<()> {
    fs::write(path, text).map_err(|e| told(path, &e))
}

/// A command with its arguments.
pub fn cmd<A: AsRef<OsStr>>(program: &str, args: impl IntoIterator<Item = A>) -> Command {
    let mut c = Command::new(program);
    c.args(args);
    c
}
