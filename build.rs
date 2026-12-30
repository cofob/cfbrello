fn main() {
    // The names of the frontend files change with each build. Without a frontend, the API still works.
    std::fs::create_dir_all("web/dist").expect("web/ is writable");
    println!("cargo::rerun-if-changed=web/dist");
}
