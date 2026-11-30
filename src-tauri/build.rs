fn main() {
    // Native macOS frameworks used directly through FFI (see src/macos/).
    #[cfg(target_os = "macos")]
    for fw in [
        "ApplicationServices", // Accessibility (AX*), CGEvent keyboard posting
        "IOKit",               // GPU statistics (IOAccelerator)
        "Metal",               // GPU device information
        "AVFoundation",        // microphone permission status
        "AppKit",              // NSPasteboard, NSWorkspace
    ] {
        println!("cargo:rustc-link-lib=framework={fw}");
    }
    tauri_build::build()
}
