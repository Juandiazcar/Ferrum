//! The `main` of the tests that need the main thread, or a process of one thread.

/// A test: its name and its function.
pub(crate) type Test = (&'static str, fn());

/// Speaks the part of the libtest protocol that `cargo test` and `cargo nextest` use: `--list`,
/// `--ignored` (nothing is ignored), and an exact name filter.
pub(crate) fn run(tests: &[Test]) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--ignored") {
        return;
    }
    if args.iter().any(|arg| arg == "--list") {
        for (name, _) in tests {
            println!("{name}: test");
        }
        return;
    }
    let filter = args.iter().find(|arg| !arg.starts_with('-'));
    for (name, test) in tests {
        if filter.is_none_or(|filter| name.contains(filter.as_str())) {
            test();
            println!("test {name} ... ok");
        }
    }
}
