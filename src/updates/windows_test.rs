// Serve a signed GitHub-style release on loopback. Only the Windows test
// harness accepts this origin. The distributed app always uses GitHub HTTPS.
use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;

#[test]
fn signed_windows_download() -> R<()> {
    let temp = std::env::temp_dir().join(format!("Folio update {}", unique()));
    fs::create_dir(&temp)?;
    std::env::set_var("FOLIO_ROOT", &temp);
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let origin = format!("http://{}", listener.local_addr()?);
    let keys = Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap();
    save(
        &path("trust.json"),
        &json!({
            "origin":origin,"publicKey":STANDARD.encode(keys.public_key().as_ref())
        }),
    )?;
    let bytes = fs::read(std::env::current_exe()?)?;
    let digest = hash(&bytes);
    let payload = json!({
        "platform":"windows-x64","version":"999.0.0","build":build("999.0.0"),
        "channel":"stable","size":bytes.len(),"sha256":digest,"changes":["Test release"],
        "minimumLauncher":1,"minimumSyncProtocol":1,"dataSchema":1,"rollbackCompatible":true
    })
    .to_string();
    let signature = STANDARD.encode(keys.sign(payload.as_bytes()).as_ref());
    let manifest = serde_json::to_vec(&json!({"targets":{
        "windows-x64":{"payload":payload,"signature":signature}
    }}))?;
    let server = std::thread::spawn(move || {
        let asset = "download/v999.0.0/Folio-Windows-x64.exe";
        let mut damaged = bytes.clone();
        damaged[512] ^= 1;
        for (file, body) in [
            ("latest/download/manifest.json", manifest),
            (asset, damaged),
            (asset, bytes),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines();
            assert_eq!(
                lines.next().unwrap().unwrap(),
                format!("GET /javiersuweijie/kindle-folio/releases/{file} HTTP/1.1")
            );
            while !lines.next().unwrap().unwrap().is_empty() {}
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    job(&["check".into()])?;
    let args = ["download".into(), digest];
    assert!(job(&args).unwrap_err().to_string().contains("damaged"));
    assert!(State::load()?.pending.is_none());
    assert!(!slot_path("a").join("download.partial").exists());
    job(&args)?;
    server.join().unwrap();
    let candidate = choose()?.unwrap();
    assert_eq!(candidate, slot_path("a").join("folio.exe"));
    complete(false, &candidate);
    assert_eq!(State::load()?.active, "");
    assert!(State::load()?.trial.is_none());
    fs::remove_dir_all(temp)?;
    Ok(())
}
