fn main() {
    // The page is embedded in the program, so rebuild when it changes.
    println!("cargo:rerun-if-changed=web");
}
