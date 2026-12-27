//! A server that is asked for `https`, and a program that asks it, trusting nobody else.

use std::path::Path;
use std::process::Command;

#[test]
fn a_server_can_keep_a_secret() {
    // The program leaves a file there.
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("https");
    std::fs::create_dir_all(&folder).unwrap();
    for file in ["main.gs", "authority.pem", "certificate.pem", "key.pem"] {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/https").join(file);
        std::fs::copy(from, folder.join(file)).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_ghost"))
        .arg("main.gs")
        .current_dir(&folder)
        .env("SSL_CERT_FILE", folder.join("authority.pem"))
        .output()
        .unwrap();
    let here = format!("{}{}", folder.display(), std::path::MAIN_SEPARATOR);
    let text =
        |bytes: &[u8]| String::from_utf8_lossy(bytes).replace("\r\n", "\n").replace(&here, "");
    assert_eq!(text(&output.stderr), "");
    let want = "\
https https:
/long true
/packed true
/file true
true
1 2 3 
20
1000
hello
left
400 This server wants to be asked for https://
its certificate is for another host
argument error: `listen()` needs both `certificate` and `key`
argument error: `listen()` expects `certificate` to be the path of a file, got 5
system error: `listen()` failed: read nothing.pem: no such file or directory
system error: `listen()` failed: key.pem has no certificate
system error: `listen()` failed: certificate.pem has no private key
system error: `listen()` failed: the private key belongs to another certificate
";
    assert_eq!(text(&output.stdout), want);
}
