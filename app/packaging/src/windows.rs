//! Windows: a setup program made with Inno Setup, and a `.zip` to unpack anywhere.

use std::env;
use std::fs;
use std::path::PathBuf;

use crate::{Job, Outcome, VERSION, cmd, copy, make_folder, run, told};

pub fn package(job: &Job) -> Outcome<Vec<PathBuf>> {
    let bytes = fs::read(&job.program).map_err(|e| told(&job.program, &e))?;
    let runtime = b"VCRUNTIME140";
    if bytes
        .windows(runtime.len())
        .any(|w| w.eq_ignore_ascii_case(runtime))
    {
        return Err("the program needs Microsoft's Visual C++ runtime".to_owned());
    }
    let folder = job.work.join("AVA");
    make_folder(&folder)?;
    copy(&job.program, &folder.join("AVA.exe"))?;
    job.put_texts(&folder)?;

    let zip = job.file("windows", ".zip");
    // Windows' own tar writes the folders in a `.zip` with "/", as the format asks. PowerShell's
    // Compress-Archive wrote "\\", which unpacks badly on other systems.
    let system = env::var_os("SystemRoot").ok_or("Windows has no SystemRoot")?;
    let tar = PathBuf::from(system).join("System32").join("tar.exe");
    run(cmd(&tar.to_string_lossy(), ["-a", "-c", "-f"])
        .arg(&zip)
        .arg("-C")
        .arg(&job.work)
        .arg("AVA"))?;

    let setup = job.file("windows", "-setup.exe");
    let name = setup.file_stem().unwrap_or_default().to_string_lossy();
    let installed = ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(env::var_os)
        .map(|p| PathBuf::from(p).join("Inno Setup 6").join("ISCC.exe"))
        .find(|p| p.exists());
    let compiler = installed.ok_or("Inno Setup 6 is not installed")?;
    run(cmd(&compiler.to_string_lossy(), ["/Qp"])
        .arg(format!("/DVersion={VERSION}"))
        .arg(format!("/DFrom={}", folder.display()))
        .arg(format!("/DTo={}", job.dist.display()))
        .arg(format!("/DName={name}"))
        .arg(job.root.join("packaging/ava.iss")))?;
    Ok(vec![setup, zip])
}
