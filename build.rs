fn main() {
    println!("cargo:rerun-if-changed=assets/rustyfences.rc");
    println!("cargo:rerun-if-changed=assets/rustyfences.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let version = concat!(
            env!("CARGO_PKG_VERSION_MAJOR"),
            ",",
            env!("CARGO_PKG_VERSION_MINOR"),
            ",",
            env!("CARGO_PKG_VERSION_PATCH"),
            ",0"
        );
        let resources = [
            format!("RF_VERSION={version}"),
            format!("RF_VERSION_TEXT={:?}", env!("CARGO_PKG_VERSION")),
            format!("RF_AUTHOR={:?}", env!("CARGO_PKG_AUTHORS")),
            format!("RF_DESCRIPTION={:?}", env!("CARGO_PKG_DESCRIPTION")),
            format!("RF_WEBSITE={:?}", env!("CARGO_PKG_HOMEPAGE")),
        ];
        embed_resource::compile("assets/rustyfences.rc", &resources)
            .manifest_required()
            .expect("embed the RustyFences icon and version metadata");
    }
}
