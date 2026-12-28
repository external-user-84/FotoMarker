fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "FotoMarker")
        .set("FileDescription", "FotoMarker")
        .compile()
        .expect("embedding the icon failed");
}
