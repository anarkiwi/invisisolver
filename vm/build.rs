use std::process::Command;
fn main() {
    println!("cargo:rerun-if-changed=../prepare.sh");
    println!("cargo:rerun-if-changed=../vm.patch");
    let status = Command::new("./prepare.sh")
        .current_dir("..")
        .status()
        .expect("could not run prepare.sh");
    assert!(status.success(), "failed to prepare encrusted-heart");
}
