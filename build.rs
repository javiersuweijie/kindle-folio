use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=assets");
    let mut index = String::from("static PNG:&[(&str,&[u8])]=&[\n");
    for p in fs::read_dir("assets").unwrap().flatten().map(|e| e.path()) {
        if p.extension().is_some_and(|s| s == "png") {
            index += &format!(
                "(\"{}\",include_bytes!(r#\"{}\"#)),\n",
                p.file_stem().unwrap().to_str().unwrap(),
                p.canonicalize().unwrap().display()
            );
        }
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("assets.rs"),
        index + "];",
    )
    .unwrap();
    if env::var_os("CARGO_FEATURE_KINDLE").is_some() {
        println!("cargo:rerun-if-changed=kindle/display.c");
        println!("cargo:rerun-if-changed=kindle/refresh.h");
        cc::Build::new()
            .file("kindle/display.c")
            .include("kindle/FBInk")
            .define("FBINK_FOR_KINDLE", None)
            .define("FBINK_MINIMAL", None)
            .define("FBINK_VERSION", Some("\"master-886f25f\""))
            .file("kindle/FBInk/fbink.c")
            .file("kindle/FBInk/cutef8/utf8.c")
            .file("kindle/FBInk/cutef8/dfa.c")
            .warnings(false)
            .compile("fbink");
    }
}
