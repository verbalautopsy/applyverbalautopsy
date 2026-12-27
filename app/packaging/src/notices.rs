//! The notices of the libraries inside AVA. Their licences ask that these go with every copy. The
//! file covers all the systems AVA is made for, is committed, and is shown by the program; a test
//! fails if a library was added or changed since it was written.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Outcome, output, told, write as put};

pub const FILE: &str = "crates/ava-app/assets/third-party-notices.txt";

const TARGETS: [&str; 4] = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
];

const MIT: &str = "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the \"Software\"), to deal in the Software without restriction, including without
limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software,
and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
";

/// The packages inside the parts of Rust's standard library that a program carries.
const IN_RUST: [&str; 6] = [
    "cfg-if",
    "gimli",
    "hashbrown",
    "libc",
    "memchr",
    "rustc-demangle",
];
/// Two more, which the page of notices that comes with Rust leaves out. (It also leaves out
/// miniz_oxide and adler2, which are among AVA's own libraries.)
const NOT_NAMED: [(&str, &str); 2] = [
    ("addr2line", "2016-2018 The gimli Developers"),
    ("object", "2015 The Gimli Developers"),
];

/// A library: name, version and licence.
type Library = (String, String, String);

fn libraries(root: &Path) -> Outcome<BTreeSet<Library>> {
    let mut all = BTreeSet::new();
    for target in TARGETS {
        let text = output(
            Command::new(env::var_os("CARGO").unwrap_or("cargo".into()))
                .args([
                    "tree", "-q", "--locked", "-p", "ava-app", "--prefix", "none",
                ])
                // GitHub's builds ask for colours (CARGO_TERM_COLOR), whose codes would be in the text.
                .args(["--color", "never"])
                .args(["-e", "normal,no-proc-macro", "-f", "{p}|{l}"])
                .args(["--target", target])
                .current_dir(root),
        )?;
        for line in text.lines() {
            let line = line.trim_end_matches(" (*)");
            let Some((what, licence)) = line.split_once('|') else {
                continue;
            };
            let mut words = what.split_whitespace();
            let (Some(name), Some(version)) = (words.next(), words.next()) else {
                continue;
            };
            if !name.starts_with("ava-") {
                let version = version.trim_start_matches('v');
                all.insert((name.into(), version.into(), licence.into()));
            }
        }
    }
    Ok(all)
}

fn heading((name, version, licence): &Library) -> String {
    format!("{name} {version} ({licence})")
}

/// Where cargo keeps the sources.
fn sources() -> Outcome<Vec<PathBuf>> {
    let home = env::var_os("CARGO_HOME").map(PathBuf::from);
    let home = home.or_else(|| Some(env::home_dir()?.join(".cargo")));
    let all = home.ok_or("no home folder")?.join("registry/src");
    let folders = fs::read_dir(&all).map_err(|e| told(&all, &e))?;
    Ok(folders.flatten().map(|f| f.path()).collect())
}

/// The licence texts in a library's folder, down to `depth` folders.
fn texts(folder: &Path, depth: usize, found: &mut Vec<String>) {
    let mut files: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .collect();
    files.sort();
    for f in files {
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        let name = name.to_lowercase();
        let code = [".rs", ".toml", ".ttf"].iter().any(|e| name.ends_with(e));
        let words = [
            "license",
            "licence",
            "copying",
            "notice",
            "copyright",
            "ofl",
            "ufl",
            "hack",
            "icons",
        ];
        if f.is_dir() {
            if depth > 0 && !["src", "tests", "examples", "benches"].contains(&name.as_str()) {
                texts(&f, depth - 1, found);
            }
        } else if !code
            && words.iter().any(|w| name.contains(w))
            && let Ok(text) = fs::read_to_string(&f)
        {
            let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
            found.push(lines.join("\n").trim().to_owned());
        }
    }
}

fn is_mit(text: &str) -> bool {
    text.contains("Permission is hereby granted, free of charge")
}

/// The notice AVA gives for a library: its MIT text where that is a choice, else all its texts.
fn notice(library: &Library, sources: &[PathBuf]) -> Outcome<Vec<String>> {
    let (name, version, licence) = library;
    let folder = sources
        .iter()
        .map(|s| s.join(format!("{name}-{version}")))
        .find(|f| f.exists());
    let folder = folder.ok_or(format!("{name} {version} is not on this computer"))?;
    let mut found = Vec::new();
    texts(&folder, 1, &mut found);
    let choice = !licence.contains("AND");
    if choice && let Some(mit) = found.iter().find(|t| is_mit(t) && t.len() < 3000) {
        return Ok(vec![mit.clone()]);
    }
    if !found.is_empty() {
        return Ok(found);
    }
    // No text in the package: the standard one, with the authors it names.
    let file = folder.join("Cargo.toml");
    let about = fs::read_to_string(&file).map_err(|e| told(&file, &e))?;
    let authors = about
        .split("\nauthors = [")
        .nth(1)
        .and_then(|t| t.split(']').next())
        .map(|t| t.replace(['"', '\n'], " "))
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .map(|t| t.trim_end_matches(',').to_owned())
        .unwrap_or_else(|| format!("the authors of {name}"));
    match licence.as_str() {
        l if choice && l.contains("MIT") => Ok(vec![format!("Copyright (c) {authors}\n\n{MIT}")]),
        l @ ("BSL-1.0" | "Apache-2.0") => Ok(vec![format!("STANDARD {l} {authors}")]),
        l => Err(format!("{name} {version}: no text for the licence {l}")),
    }
}

/// The version of Rust that builds AVA, from `rust-toolchain.toml`.
fn rust_version(root: &Path) -> Outcome<String> {
    let file = root.join("rust-toolchain.toml");
    let text = fs::read_to_string(&file).map_err(|e| told(&file, &e))?;
    let line = text.lines().find_map(|l| l.strip_prefix("channel = "));
    let version = line.ok_or("rust-toolchain.toml names no channel")?;
    Ok(version.trim_matches('"').to_owned())
}

fn rust_heading(version: &str) -> String {
    format!("The Rust standard library {version} (MIT OR Apache-2.0)")
}

/// The notices of Rust's standard library, from the page that comes with it.
fn rust(version: &str) -> Outcome<String> {
    let folder = output(Command::new("rustc").args(["--print", "sysroot"]))?;
    let folder = Path::new(folder.trim()).join("share/doc/rust");
    let read = |name: &str| {
        let file = folder.join(name);
        fs::read_to_string(&file).map_err(|e| told(&file, &e))
    };
    let page = read("COPYRIGHT-library.html")?;
    let mut text = format!(
        "Copyright (c) The Rust Project Contributors (https://thanks.rust-lang.org)\n\n{MIT}\n\
         Its tables of letters are under the Unicode licence. Copyright (c) 1991-2024 Unicode, Inc.\n\n{}\n\n\
         Its arithmetic for the processor (compiler-builtins) comes in part from LLVM. Copyright (c) 2003-2019 \
         University of Illinois at Urbana-Champaign; Apache License 2.0 with this exception:\n\n{}\n",
        read("licenses/Unicode-3.0.txt")?.trim(),
        read("licenses/LLVM-exception.txt")?.trim()
    );
    for name in IN_RUST {
        // Each package has a heading with its name and version, and then its texts.
        let mut any = false;
        for part in page.split("<h3>").skip(1) {
            let (title, rest) = part.split_once("</h3>").unwrap_or((part, ""));
            let title = title.trim_start_matches(|c: char| !c.is_ascii_alphabetic());
            let numbered = title.strip_prefix(name).and_then(|t| t.strip_prefix('-'));
            let Some(number) = numbered.filter(|n| n.starts_with(|c: char| c.is_ascii_digit()))
            else {
                continue;
            };
            let mit = rest
                .split("<pre>")
                .skip(1)
                .filter_map(|t| t.split_once("</pre>"))
                .map(|(t, _)| plain(t))
                .find(|t| is_mit(t));
            let mit = mit.ok_or(format!("{title}: no MIT text"))?;
            any = true;
            let _ = write!(text, "\nInside it: {name} {number}\n\n{}\n", mit.trim());
        }
        if !any {
            return Err(format!("{name} is not in Rust {version}'s notices"));
        }
    }
    for (name, holder) in NOT_NAMED {
        let _ = write!(
            text,
            "\nInside it: {name}\n\nCopyright (c) {holder}\n\n{MIT}"
        );
    }
    Ok(text)
}

/// A text without the signs that HTML writes with letters.
fn plain(html: &str) -> String {
    let signs = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#34;", "\""),
        ("&#39;", "'"),
        ("&#x27;", "'"),
        ("&amp;", "&"),
    ];
    let text = signs
        .iter()
        .fold(html.to_owned(), |t, (from, to)| t.replace(from, to));
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n")
}

pub fn write(root: &Path) -> Outcome<()> {
    let sources = sources()?;
    let all = libraries(root)?;
    // A text used by many libraries appears once.
    let mut by_text: BTreeMap<Vec<String>, Vec<&Library>> = BTreeMap::new();
    for l in &all {
        by_text.entry(notice(l, &sources)?).or_default().push(l);
    }
    // The standard texts, taken from a library that has them.
    let standard = |start: &str| {
        let whole = by_text.keys().flatten().find(|t| {
            t.contains(start) && !t.starts_with("STANDARD") && t.contains("Licen")
                || t.starts_with(start)
        });
        whole.cloned().ok_or(format!("no text begins with {start}"))
    };
    let mut groups: Vec<(Vec<&Library>, String)> = Vec::new();
    for (texts, libraries) in &by_text {
        let mut whole = Vec::new();
        for t in texts {
            whole.push(match t.strip_prefix("STANDARD ") {
                Some(t) => {
                    let (licence, authors) = t.split_once(' ').unwrap_or((t, ""));
                    let start = match licence {
                        "BSL-1.0" => "Boost Software License - Version 1.0",
                        _ => "END OF TERMS AND CONDITIONS",
                    };
                    format!("Copyright (c) {authors}\n\n{}", standard(start)?)
                }
                None => t.clone(),
            });
        }
        groups.push((libraries.clone(), whole.join("\n\n")));
    }
    groups.sort();
    let mut text = format!(
        "AVA is built with Rust's standard library, the typeface Inter and these {} open-source libraries. Each is used \
         under the licence printed with it.\n\
         The licence of AVA itself is the GNU General Public License, version 3 or later.\n",
        all.len()
    );
    let line = "=".repeat(80);
    let inter = root.join("crates/ava-app/assets/fonts/Inter-LICENSE.txt");
    let inter = fs::read_to_string(&inter).map_err(|e| told(&inter, &e))?;
    let _ = write!(
        text,
        "\n{line}\nInter, the typeface (OFL-1.1)\n{line}\n\n{}\n",
        inter.trim()
    );
    let version = rust_version(root)?;
    let _ = write!(
        text,
        "\n{line}\n{}\n{line}\n\n{}",
        rust_heading(&version),
        rust(&version)?
    );
    for (libraries, notice) in groups {
        let _ = write!(text, "\n{line}\n");
        for l in libraries {
            let _ = writeln!(text, "{}", heading(l));
        }
        let _ = write!(text, "{line}\n\n{notice}\n");
    }
    put(&root.join(FILE), text)?;
    println!("{FILE}: {} libraries", all.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notices_cover_exactly_the_libraries_in_the_program() {
        let root = crate::root();
        let text = fs::read_to_string(root.join(FILE)).unwrap();
        let lines: BTreeSet<&str> = text.lines().collect();
        let all = libraries(&root).unwrap();
        for l in &all {
            let h = heading(l);
            assert!(lines.contains(h.as_str()), "{h}: run `ava-package notices`");
        }
        let rust = rust_heading(&rust_version(&root).unwrap());
        assert!(
            lines.contains(rust.as_str()),
            "{rust}: run `ava-package notices`"
        );
        assert!(text.contains(&format!(" {} open-source libraries", all.len())));
    }
}
