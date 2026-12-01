// Embeds the Serenia icon and name in the Windows .exe. Other platforms get theirs from the installer.
fn main() {
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/icons/icon.ico")
        .set("ProductName", "Serenia")
        .set("FileDescription", "Serenia")
        .compile()
        .expect("embed Windows icon");
}
