fn main() {
    slint_build::compile("src/ui/main.slint").unwrap();
    println!("cargo:rerun-if-changed=src/ui");
}
