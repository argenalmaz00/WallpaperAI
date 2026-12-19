fn main() {
    slint_build::compile("ui/appwindow.slint").expect("failed to compile Slint UI");
    println!("cargo:rerun-if-changed=ui/appwindow.slint");
}
