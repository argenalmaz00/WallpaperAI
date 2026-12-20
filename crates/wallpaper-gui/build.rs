include!("../../scripts/build_support/embed_icon.rs");

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("translations");
    slint_build::compile_with_config("ui/appwindow.slint", config)
        .expect("failed to compile Slint UI");
    println!("cargo:rerun-if-changed=ui/appwindow.slint");
    println!("cargo:rerun-if-changed=translations/ru/LC_MESSAGES/wallpaper-gui.po");
    println!("cargo:rerun-if-changed=../../../assets/wallpaperai-256.png");
    embed_app_icon();
}
