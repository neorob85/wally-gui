fn main() {
    // compiles ui/app.slint into Rust code at build time
    slint_build::compile("ui/app.slint").expect("error in the .slint file");
}
