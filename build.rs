fn main() {
    // rebuild when a migration is added, since they're embedded in the binary
    println!("cargo:rerun-if-changed=migrations");
}
