//! Gives the Windows program its icon and the details that Explorer shows.

fn main() {
    #[cfg(windows)]
    {
        let icon = "../../packaging/assets/AVA.ico";
        println!("cargo::rerun-if-changed={icon}");
        let mut about = winresource::WindowsResource::new();
        about
            .set_icon(icon)
            .set("ProductName", "AVA")
            .set("FileDescription", "AVA (apply verbal autopsy)")
            .set(
                "LegalCopyright",
                "© 2026 Samuel J. Clark. GPL-3.0-or-later.",
            );
        if let Err(e) = about.compile() {
            println!("cargo::error=the program's icon: {e}");
        }
    }
}
