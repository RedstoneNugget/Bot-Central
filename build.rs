// Puts the app icon into the Windows .exe (shown in Explorer, taskbar and the installer).
fn main() {
    println!("cargo:rerun-if-changed=assets/icons/app.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/app.ico");
        res.set("ProductName", "Bot Central");
        res.set("FileDescription", "Bot Central – Minecraft bot control");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the icon: {e}");
        }
    }
}
