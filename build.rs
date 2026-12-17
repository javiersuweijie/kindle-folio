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
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=windows/host.c");
        windows_resources();
        cc::Build::new()
            .file("windows/host.c")
            .flag_if_supported("/utf-8")
            .flag_if_supported("/std:c11")
            .compile("folio_host");
        for lib in ["user32", "gdi32", "shell32", "comdlg32", "wininet", "ole32"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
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

fn windows_resources() {
    use std::process::Command;
    println!("cargo:rerun-if-changed=windows/folio.rc");
    println!("cargo:rerun-if-changed=kindle/icon.png");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // ICO with a single PNG image, reusing the 192 px launcher icon.
    let png = include_bytes!("kindle/icon.png");
    let mut icon = vec![0, 0, 1, 0, 1, 0, 192, 192, 0, 0, 1, 0, 32, 0];
    icon.extend((png.len() as u32).to_le_bytes());
    icon.extend(22u32.to_le_bytes());
    icon.extend(png);
    fs::write(out.join("folio.ico"), icon).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let rc = fs::read_to_string("windows/folio.rc")
        .unwrap()
        .replace(
            "@NUMERIC@",
            &version.split('-').next().unwrap().replace('.', ","),
        )
        .replace("@VERSION@", version);
    fs::write(out.join("folio.rc"), rc).unwrap();
    let (tool, args, file) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        (
            "rc.exe",
            &["/nologo", "/fofolio.res", "folio.rc"][..],
            "folio.res",
        )
    } else {
        (
            "x86_64-w64-mingw32-windres",
            &["-O", "coff", "folio.rc", "folio.o"][..],
            "folio.o",
        )
    };
    let status = Command::new(tool)
        .args(args)
        .current_dir(&out)
        .status()
        .expect("Install the Windows resource compiler and add it to PATH");
    assert!(
        status.success(),
        "Could not compile Windows icon and version"
    );
    println!("cargo:rustc-link-arg={}", out.join(file).display());
}
