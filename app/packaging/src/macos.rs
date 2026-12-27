//! macOS: `AVA.app` in a `.dmg`.

use std::env;
use std::path::{Path, PathBuf};

use crate::{Job, Outcome, VERSION, cmd, copy, make_folder, output, run, self_test, write};

/// The oldest macOS AVA runs on.
pub const OLDEST: &str = "11.0";

pub fn package(job: &Job) -> Outcome<Vec<PathBuf>> {
    let folder = job.work.join("AVA");
    let app = folder.join("AVA.app");
    let inside = app.join("Contents");
    make_folder(&inside.join("MacOS"))?;
    make_folder(&inside.join("Resources"))?;
    let program = inside.join("MacOS/AVA");
    copy(&job.program, &program)?;
    copy(
        &job.root.join("packaging/assets/AVA.icns"),
        &inside.join("Resources/AVA.icns"),
    )?;
    write(&inside.join("Info.plist"), info())?;
    oldest(&program)?;

    // “-” signs with no name, for a trial on this Mac.
    let identity = env::var("APPLE_SIGN_IDENTITY").unwrap_or_default();
    let named = !identity.is_empty();
    let sign = |what: &Path| {
        let mut c = cmd("codesign", ["--force", "--sign"]);
        c.arg(if named { &identity } else { "-" });
        if named {
            c.args(["--options", "runtime", "--timestamp"]);
        }
        run(c.arg(what))
    };
    sign(&app)?;
    run(cmd("codesign", ["--verify", "--deep", "--strict"]).arg(&app))?;
    self_test(&program)?;

    job.put_texts(&folder)?;
    run(cmd("ln", ["-s", "/Applications"]).arg(folder.join("Applications")))?;
    let dmg = job.file("macos", ".dmg");
    run(
        cmd("hdiutil", ["create", "-quiet", "-ov", "-volname", "AVA"])
            .args(["-fs", "HFS+", "-format", "UDZO", "-srcfolder"])
            .args([&folder, &dmg]),
    )?;
    if !named {
        println!("Not signed: APPLE_SIGN_IDENTITY names no certificate.");
        return Ok(vec![dmg]);
    }
    sign(&dmg)?;
    let Some(login) = login() else {
        println!("Signed, not notarised: no login is given.");
        return Ok(vec![dmg]);
    };
    // It can end well although Apple refused the file, so only its words count.
    let submit = ["notarytool", "submit", "--wait", "--timeout", "40m"];
    let answer = match output(cmd("xcrun", submit).args(&login).arg(&dmg)) {
        Ok(text) | Err(text) => text,
    };
    println!("{answer}");
    if !accepted(&answer) {
        if let Some(id) = submission(&answer) {
            // Apple's reasons, file by file. There are none while it is still at work.
            let log = cmd("xcrun", ["notarytool", "log", id])
                .args(&login)
                .status();
            println!("Submission {id}. Apple's reasons are above, if it gave any ({log:?}).");
        }
        return Err("Apple's notary service did not accept the .dmg".to_owned());
    }
    run(cmd("xcrun", ["stapler", "staple"]).arg(&dmg))?;
    run(cmd("xcrun", ["stapler", "validate"]).arg(&dmg))?;
    let open = [
        "-a",
        "-t",
        "open",
        "--context",
        "context:primary-signature",
        "-vv",
    ];
    let judged = output(cmd("spctl", open).arg(&dmg))?;
    println!("{judged}");
    if !judged.contains("source=Notarized Developer ID") {
        return Err("macOS does not see the .dmg as notarised".to_owned());
    }
    Ok(vec![dmg])
}

/// The parts of the login, and the variables that hold them.
pub const LOGIN: [(&str, &str); 3] = [
    ("--apple-id", "APPLE_ID"),
    ("--password", "APPLE_APP_PASSWORD"),
    ("--team-id", "APPLE_TEAM_ID"),
];

/// The notary service's login. Never printed.
fn login() -> Option<Vec<String>> {
    let given = |name| env::var(name).ok().filter(|v| !v.is_empty());
    if let Some(profile) = given("AVA_NOTARY_PROFILE") {
        return Some(vec!["--keychain-profile".to_owned(), profile]);
    }
    let mut args = Vec::new();
    for (option, name) in LOGIN {
        args.extend([option.to_owned(), given(name)?]);
    }
    Some(args)
}

/// Whether the notary service accepted the file, from what `notarytool submit --wait` prints.
fn accepted(answer: &str) -> bool {
    let mut lines = answer.lines().map(str::trim);
    lines.any(|l| l == "status: Accepted")
}

/// The submission's number, which its log is asked for by.
fn submission(answer: &str) -> Option<&str> {
    answer.lines().find_map(|l| l.trim().strip_prefix("id: "))
}

/// Fails if the program asks for a newer macOS than we say.
fn oldest(program: &Path) -> Outcome<()> {
    let text = output(cmd("otool", ["-l"]).arg(program))?;
    let of = |line: &str| line.trim().strip_prefix("minos ").map(str::to_owned);
    // Intel programs for old systems say it as “version” under LC_VERSION_MIN_MACOSX.
    let old = || {
        let rest = text.split("LC_VERSION_MIN_MACOSX").nth(1)?;
        let line = rest.lines().find(|l| l.trim().starts_with("version "))?;
        line.split_whitespace().nth(1).map(str::to_owned)
    };
    match text.lines().find_map(of).or_else(old) {
        Some(v) if v == OLDEST => Ok(()),
        v => Err(format!("the program needs macOS {v:?}, not {OLDEST}")),
    }
}

fn info() -> String {
    let entry = |(k, v): (&str, &str)| format!("\t<key>{k}</key>\n\t<string>{v}</string>\n");
    let text: String = [
        ("CFBundleName", "AVA"),
        ("CFBundleDisplayName", "AVA"),
        ("CFBundleExecutable", "AVA"),
        ("CFBundleIdentifier", "org.verbalautopsy.ava"),
        ("CFBundleIconFile", "AVA"),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", VERSION),
        ("CFBundleVersion", VERSION),
        ("LSMinimumSystemVersion", OLDEST),
        ("LSApplicationCategoryType", "public.app-category.medical"),
        (
            "NSHumanReadableCopyright",
            "© 2026 Samuel J. Clark. GPL-3.0-or-later.",
        ),
    ]
    .map(entry)
    .concat();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{text}\t<key>NSHighResolutionCapable</key>\n\t<true/>\n</dict>\n</plist>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_accepted_is_accepted() {
        // What notarytool 1.1.4 prints when it does not write to a terminal.
        let answer = |status: &str| {
            format!(
                "Conducting pre-submission checks for AVA.dmg and initiating connection to the Apple notary service...\n\
                 Submission ID received\n  id: 2efe2717-52ef-43a5-96dc-0797e4ca1041\nSuccessfully uploaded file\n  \
                 id: 2efe2717-52ef-43a5-96dc-0797e4ca1041\n  path: /ava/dist/AVA.dmg\nWaiting for processing to complete.\n\
                 \rCurrent status: In Progress...\rCurrent status: {status}.......Processing complete\n  \
                 id: 2efe2717-52ef-43a5-96dc-0797e4ca1041\n  status: {status}\n"
            )
        };
        assert!(accepted(&answer("Accepted")));
        assert!(!accepted(&answer("Invalid")));
        assert!(!accepted("HTTP status code: 401. Invalid credentials."));
        let id = submission(&answer("Invalid")).map(str::to_owned);
        assert_eq!(id.as_deref(), Some("2efe2717-52ef-43a5-96dc-0797e4ca1041"));
        assert_eq!(submission("HTTP status code: 401."), None);
    }
}
