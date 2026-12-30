fn main() {
    // icono.o sale de icono.rc: windres icono.rc -O coff -o icono.o
    println!("cargo:rerun-if-changed=icono.o");
    println!("cargo:rustc-link-arg-bins={}/icono.o", std::env::var("CARGO_MANIFEST_DIR").unwrap());
}
