fn main() {
    println!("cargo:rerun-if-changed=assets/rustyfences.rc");
    println!("cargo:rerun-if-changed=assets/rustyfences.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/rustyfences.rc", embed_resource::NONE)
            .manifest_required()
            .expect("embed the RustyFences icon");
    }
}
