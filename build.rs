fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/app.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "Rust 日历");
        res.set("FileDescription", "Rust + CPUI 轻量桌面日历");
        res.compile().expect("failed to compile Windows icon resource");
    }
}
