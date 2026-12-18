// Linux-only test entry point for the real, mock-device session tree.
#[test]
fn role() {
    let Ok(role) = std::env::var("FOLIO_TEST_ROLE") else {
        return;
    };
    let rc = match role.as_str() {
        "--bootstrap" => crate::supervisor::launch(),
        "--runtime-v1" => crate::supervisor::run(),
        "--recover-ui" => crate::supervisor::emergency(),
        "check" | "download" => {
            let mut args = vec![role];
            if let Ok(hash) = std::env::var("TEST_DIGEST") {
                args.push(hash);
            }
            match crate::updates::job(&args) {
                Ok(_) => 0,
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
        _ => 2,
    };
    std::process::exit(rc)
}
