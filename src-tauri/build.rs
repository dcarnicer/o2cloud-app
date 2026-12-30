fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    // Where there is a photo library to read (photos.rs).
    println!("cargo:rustc-check-cfg=cfg(photos)");
    if matches!(target_os.as_str(), "macos" | "ios" | "android") {
        println!("cargo:rustc-cfg=photos");
    }
    if target_os == "macos" {
        // PhotoKit bridge. Compiled into the app so macOS attributes the
        // Photos permission to Cúmulo itself (not to a helper process).
        println!("cargo:rerun-if-changed=src/photos.m");
        println!("cargo:rerun-if-changed=src/picture.m");
        let mut build = cc::Build::new();
        build
            .file("src/photos.m")
            .file("src/picture.m")
            .flag("-fobjc-arc")
            .flag("-Wno-deprecated-declarations");
        let compiler = build.get_compiler().path().to_path_buf();
        build.compile("o2_photos");
        println!("cargo:rustc-link-lib=framework=Photos");
        println!("cargo:rustc-link-lib=framework=ImageIO");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=Foundation");

        // `@available` in photos.m expands to calls to
        // ___isPlatformVersionAtLeast, which lives in clang's compiler-rt.
        // Cargo links Rust binaries with -nodefaultlibs, so clang does not add
        // that archive on its own and the link fails with an undefined symbol.
        link_compiler_rt(&compiler);
    }

    if target_os == "ios" {
        // The login's web view (ios_login.rs), what the app asks of iOS
        // (ios_app.rs), uploading (ios_uploads.rs), Fotos (photos.rs) and
        // the songs' covers (song_pictures.rs).
        // UIKit and WebKit are linked by the Xcode project; the other
        // frameworks, by their modules.
        println!("cargo:rerun-if-changed=src/login_ios.m");
        println!("cargo:rerun-if-changed=src/ios_app.m");
        println!("cargo:rerun-if-changed=src/uploads_ios.m");
        println!("cargo:rerun-if-changed=src/photos.m");
        println!("cargo:rerun-if-changed=src/picture.m");
        cc::Build::new()
            .file("src/login_ios.m")
            .file("src/ios_app.m")
            .file("src/uploads_ios.m")
            .flag("-fobjc-arc")
            .flag("-fmodules")
            .compile("cumulo_ios");
        // As for macOS: the names it uses go for every version since 17.
        cc::Build::new()
            .file("src/photos.m")
            .file("src/picture.m")
            .flag("-fobjc-arc")
            .flag("-fmodules")
            .flag("-Wno-deprecated-declarations")
            .compile("o2_photos");
    }

    if target_os == "windows" {
        // tauri-build links its resource (icon, version, manifest) only to
        // binaries; leave the manifest out of it and embed the same
        // Common-Controls manifest in every target, so Windows unit tests
        // (rfd/tao call TaskDialogIndirect) load too: comctl32 v5 lacks it.
        let attributes = tauri_build::Attributes::new()
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        if let Err(error) = tauri_build::try_build(attributes) {
            println!("{error:#}");
            std::process::exit(1);
        }
        let manifest =
            std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("cumulo.manifest");
        std::fs::write(
            &manifest,
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
</assembly>
"#,
        )
        .expect("writing the Windows manifest");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    } else {
        tauri_build::build();
    }
}

/// Ask the same clang that compiles the bridge where its compiler-rt archive
/// is, and link it. The path depends on the selected Xcode/Command Line Tools.
fn link_compiler_rt(compiler: &std::path::Path) {
    let output = std::process::Command::new(compiler)
        .arg("--print-file-name=libclang_rt.osx.a")
        .output();

    if let Ok(output) = output {
        if output.status.success() {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let path = std::path::PathBuf::from(path);
            if path.is_absolute() && path.is_file() {
                if let Some(dir) = path.parent() {
                    println!("cargo:rustc-link-search=native={}", dir.display());
                }
                println!("cargo:rustc-link-lib=static=clang_rt.osx");
                return;
            }
        }
    }

    // Fall back to the linker's default search paths. This keeps the build
    // working on toolchains where `--print-file-name` cannot resolve it.
    println!("cargo:rustc-link-lib=static=clang_rt.osx");
}
