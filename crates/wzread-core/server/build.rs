fn main() {
    println!("cargo:rustc-check-cfg=cfg(embed_assets)");
    let dist = std::path::Path::new("../../../dist");
    if dist.join("index.html").exists() {
        println!("cargo:rustc-cfg=embed_assets");
    }
    println!("cargo:rerun-if-changed=../../../dist");
}
