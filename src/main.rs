#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod desktop;
#[cfg(all(test, windows))]
mod test_art;

#[cfg(windows)]
fn main() {
    if let Err(error) = desktop::run() {
        rfd::MessageDialog::new()
            .set_title("Open Player")
            .set_level(rfd::MessageLevel::Error)
            .set_description(error.to_string())
            .show();
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Build the Android app with Gradle or run the desktop app on Windows.");
}
