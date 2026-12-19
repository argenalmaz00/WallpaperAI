include!("../../scripts/build_support/embed_icon.rs");

fn main() {
    slint_build::compile("ui/appwindow.slint").expect("failed to compile Slint UI");
    println!("cargo:rerun-if-changed=ui/appwindow.slint");
    println!("cargo:rerun-if-changed=../../../assets/wallpaperai-256.png");
    embed_app_icon();
}
