//! Linux: a `.tar.gz` to unpack anywhere, and an AppImage, one file that starts by itself.

use std::env;
use std::path::PathBuf;

use crate::{Job, Outcome, cmd, copy, make_folder, output, run, write};

/// The newest version of the C library AVA may need: that of Debian 10, Ubuntu 18.10 and Red Hat 8.
const GLIBC: (u32, u32) = (2, 28);

const DESKTOP: &str = "[Desktop Entry]
Type=Application
Name=AVA
Comment=Causes of death from verbal autopsy interviews
Exec=AVA
Icon=AVA
Categories=Science;MedicalSoftware;
Terminal=false
";

pub fn package(job: &Job) -> Outcome<Vec<PathBuf>> {
    let table = output(cmd("objdump", ["-T"]).arg(&job.program))?;
    let needs = table
        .split("GLIBC_")
        .skip(1)
        .filter_map(|t| {
            let mut n = t
                .split(|c: char| !c.is_ascii_digit())
                .map_while(|n| n.parse().ok());
            Some((n.next()?, n.next()?))
        })
        .max()
        .unwrap_or((0, 0));
    println!("The program needs glibc {}.{} or later.", needs.0, needs.1);
    if needs > GLIBC {
        return Err(format!("that is newer than {}.{}", GLIBC.0, GLIBC.1));
    }

    let folder = job.work.join("AVA");
    make_folder(&folder)?;
    let icon = job.root.join("packaging/assets/AVA.png");
    copy(&job.program, &folder.join("AVA"))?;
    copy(&icon, &folder.join("AVA.png"))?;
    write(&folder.join("AVA.desktop"), DESKTOP)?;
    job.put_texts(&folder)?;
    let tar = job.file("linux", ".tar.gz");
    run(cmd("tar", ["-czf"])
        .arg(&tar)
        .arg("-C")
        .arg(&job.work)
        .arg("AVA"))?;

    let Some(tool) = env::var_os("APPIMAGETOOL") else {
        println!("No AppImage: APPIMAGETOOL names no program.");
        return Ok(vec![tar]);
    };
    // An AppImage starts the file AppRun in the same folder.
    let app = job.work.join("AVA.AppDir");
    run(cmd("cp", ["-r"]).args([&folder, &app]))?;
    run(cmd("ln", ["-s", "AVA"]).arg(app.join("AppRun")))?;
    let licence = "appimage-runtime-licence.txt";
    let ours = job.root.join("packaging/assets").join(licence);
    copy(&ours, &app.join("APPIMAGE-RUNTIME-LICENCE.txt"))?;
    let image = job.file("linux", ".AppImage");
    let mut make = cmd(&tool.to_string_lossy(), [&app, &image]);
    // Without it the tool downloads the newest one, which nobody has checked.
    if let Some(runtime) = env::var_os("APPIMAGE_RUNTIME") {
        make.arg("--runtime-file").arg(runtime);
    }
    run(make
        .env("ARCH", env::consts::ARCH)
        .env("APPIMAGE_EXTRACT_AND_RUN", "1"))?;
    Ok(vec![tar, image])
}
