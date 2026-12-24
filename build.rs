//! Gives the exe its icon and details.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut details = winresource::WindowsResource::new();
        details.set_icon("assets/icon.ico");
        details.set("ProductName", "NoStatic");
        details.set("FileDescription", "NoStatic");
        details.compile().expect("the icon could not be added");
    }
}
