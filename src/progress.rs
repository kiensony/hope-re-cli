use indicatif::{ProgressBar, ProgressStyle};

pub fn bar(quiet: bool, message: String) -> ProgressBar {
    if quiet {
        return ProgressBar::hidden();
    }
    let bar = ProgressBar::new(0);
    bar.set_style(
        ProgressStyle::with_template("{msg} [{bar:28}] {percent}% {elapsed_precise}")
            .expect("valid progress template"),
    );
    bar.set_message(message);
    bar
}
