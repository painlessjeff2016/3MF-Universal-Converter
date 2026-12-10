fn main() {
    println!("cargo:rerun-if-changed=../../assets/universal-icon.ico");
    #[cfg(windows)]
    {
        winresource::WindowsResource::new()
            .set_icon("../../assets/universal-icon.ico")
            .set("FileDescription", "3MF Universal Converter")
            .set("ProductName", "3MF Universal Converter")
            .compile()
            .expect("embed the original Universal Converter Windows icon");
    }
}
