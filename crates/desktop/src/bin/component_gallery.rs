//! #88 Component Gallery: `cargo run -p cm-desktop --features native-gpui --bin component-gallery`.
//! See `cm_desktop::gallery` for the flags.
fn main() {
    match cm_desktop::gallery::parse_args(std::env::args().skip(1)) {
        Ok(options) => cm_desktop::gallery::run(options),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    }
}
