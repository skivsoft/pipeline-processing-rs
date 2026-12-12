# Coverage pre-push hook

Install the prerequisites and enable the hook once per clone:

```sh
rustup toolchain install nightly --component llvm-tools-preview
cargo install cargo-llvm-cov
git config --local core.hooksPath .githooks
```

The hook uses a POSIX shell and `awk` (included with Git for Windows). When adding the hook to Git, record it as executable so it works on Linux: `git add --chmod=+x .githooks/pre-push`.

The hook runs workspace tests with nightly coverage and rejects pushes unless every reported branch is covered. It requires tracked changes to be committed or stashed. It tests the checked-out working tree, which can differ from the refs being pushed; untracked files can also affect the tests. Normal development can continue to use stable Rust.

To inspect uncovered branches and regions, run `cargo +nightly llvm-cov --workspace --branch --html` and open `target/llvm-cov/html/index.html`.
