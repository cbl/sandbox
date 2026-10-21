# The checks every change must pass. `just check` runs them all.

[group('check')]
fmt:
    cargo fmt --check

[group('check')]
clippy:
    cargo clippy --all-targets -- -D warnings

[group('check')]
test:
    cargo test

check: fmt clippy test
