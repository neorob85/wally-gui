fn main() {
    // compila ui/app.slint in codice Rust al momento della build
    slint_build::compile("ui/app.slint").expect("errore nel file .slint");
}
