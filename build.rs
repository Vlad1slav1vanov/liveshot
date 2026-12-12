use std::{env, error::Error, fs, io, path::PathBuf};

use resvg::{tiny_skia, usvg};

fn main() -> Result<(), Box<dyn Error>> {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let files = [
            "src/recording/macos/capture.m",
            "src/recording/mp4/macos/writer.m",
            "src/controls/tray/observer.m",
            "src/controls/clipboard/pasteboard.m",
            "src/window/result/card.m",
            "src/platform/accessibility.m",
            "src/platform/startup/login.m",
        ];
        for file in files {
            println!("cargo:rerun-if-changed={file}");
        }
        cc::Build::new()
            .files(files)
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .flag("-mmacosx-version-min=14.0")
            .compile("liveshot_video");
        for framework in [
            "AVFoundation",
            "ServiceManagement",
            "QuartzCore",
            "AVFAudio",
            "CoreMedia",
            "CoreVideo",
            "ScreenCaptureKit",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
    prepare_toolbar_icons()?;

    for file in [
        "liveshot.rc",
        "liveshot.ico",
        "tray-light.ico",
        "tray-dark.ico",
        "tray-recording.ico",
    ] {
        println!("cargo:rerun-if-changed=assets/icons/{file}");
    }
    embed_resource::compile_for_everything("assets/icons/liveshot.rc", embed_resource::NONE)
        .manifest_required()?;
    Ok(())
}

fn prepare_toolbar_icons() -> Result<(), Box<dyn Error>> {
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("Cargo did not provide OUT_DIR")?);
    println!("cargo:rerun-if-changed=assets/lucide");
    let lucide = [
        "move-up-right",
        "rectangle-horizontal",
        "pencil",
        "type",
        "undo-2",
        "copy",
        "save",
        "x",
    ];
    let editor = [
        "move-region",
        "microphone",
        "microphone-off",
        "speaker",
        "speaker-off",
    ];
    for (name, dir) in lucide
        .into_iter()
        .map(|name| (name, "lucide"))
        .chain(editor.into_iter().map(|name| (name, "icons")))
    {
        let path = format!("assets/{dir}/{name}.svg");
        println!("cargo:rerun-if-changed={path}");
        let input = fs::read(path)?;
        let tree = usvg::Tree::from_data(&input, &usvg::Options::default())?;
        let mut masks = Vec::new();
        for side in [20, 25, 30, 40] {
            let mut image = tiny_skia::Pixmap::new(side, side)
                .ok_or_else(|| io::Error::other("Could not allocate toolbar mask"))?;
            let scale = side as f32 / tree.size().width();
            resvg::render(
                &tree,
                tiny_skia::Transform::from_scale(scale, scale),
                &mut image.as_mut(),
            );
            masks.extend(image.data().as_chunks::<4>().0.iter().map(|pixel| pixel[3]));
        }
        fs::write(output.join(format!("{name}.mask")), masks)?;
    }
    Ok(())
}
