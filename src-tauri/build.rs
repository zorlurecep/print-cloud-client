use std::env;
use std::fs;
use std::path::Path;

fn main() {
    if cfg!(target_os = "windows") {
        let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap();

        // Source: src-tauri/resources/pdfium.dll
        let src = Path::new(&manifest_dir)
            .join("resources")
            .join("pdfium.dll");

        // Destination: target/debug/ or target/release/
        let profile = env::var("PROFILE").unwrap();
        let dest_dir = Path::new(&manifest_dir).join("target").join(&profile);

        let dest = dest_dir.join("pdfium.dll");

        if src.exists() {
            fs::copy(&src, &dest).expect("Failed to copy pdfium.dll");
            println!("cargo:warning=Copied pdfium.dll to {}", dest.display());
        } else {
            println!("cargo:warning=pdfium.dll not found at {}", src.display());
            println!("cargo:warning=Please download pdfium.dll to src-tauri/resources/");
        }

        // Re-run if DLL changes
        println!("cargo:rerun-if-changed=resources/pdfium.dll");
    }

    tauri_build::build()
}
