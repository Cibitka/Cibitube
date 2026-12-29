fn main() {
    println!("cargo:rustc-check-cfg=cfg(cibitube_desktop_oauth)");
    println!("cargo:rerun-if-env-changed=CIBITUBE_PRIVATE_DESKTOP_CLIENT");
    // Only private desktop builds opt in. Never print credential data to Cargo.
    if let Some(path) = std::env::var_os("CIBITUBE_PRIVATE_DESKTOP_CLIENT") {
        let path = std::path::PathBuf::from(path)
            .canonicalize()
            .expect("Missing desktop client file");
        assert!(path.is_file() && std::fs::metadata(&path).unwrap().len() <= 65536);
        let path = path.to_str().expect("Non UTF-8 desktop client path");
        assert!(!path.contains(['\n', '\r']));
        println!("cargo:rerun-if-changed={path}");
        println!("cargo:rustc-env=CIBITUBE_DESKTOP_CLIENT_PATH={path}");
        println!("cargo:rustc-cfg=cibitube_desktop_oauth");
    }
    println!("cargo:rerun-if-changed=packaging/windows/player.rc");
    println!("cargo:rerun-if-changed=packaging/windows/cibitube.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let version = [
            format!("APP_MAJOR={}", env!("CARGO_PKG_VERSION_MAJOR")),
            format!("APP_MINOR={}", env!("CARGO_PKG_VERSION_MINOR")),
            format!("APP_PATCH={}", env!("CARGO_PKG_VERSION_PATCH")),
        ];
        embed_resource::compile("packaging/windows/player.rc", version)
            .manifest_required()
            .expect("Windows version information and icon are required");
    }
}
