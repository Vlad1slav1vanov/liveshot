fn main() -> Result<(), embed_resource::CompilationResult> {
    println!("cargo:rerun-if-changed=assets/icons/liveshot.rc");
    println!("cargo:rerun-if-changed=assets/icons/liveshot.ico");
    println!("cargo:rerun-if-changed=assets/icons/tray-light.ico");
    println!("cargo:rerun-if-changed=assets/icons/tray-dark.ico");

    embed_resource::compile_for_everything("assets/icons/liveshot.rc", embed_resource::NONE)
        .manifest_required()
}
