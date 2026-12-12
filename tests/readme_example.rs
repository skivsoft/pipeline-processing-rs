#[test]
fn readme_example_matches_basic() {
    let readme = include_str!("../README.md").replace("\r\n", "\n");
    let example = include_str!("../examples/basic.rs").replace("\r\n", "\n");
    let snippet = readme
        .split_once("<!-- basic-example:start -->\n```rust\n")
        .expect("README example start marker")
        .1
        .split_once("```\n<!-- basic-example:end -->")
        .expect("README example end marker")
        .0;
    assert_eq!(
        snippet, example,
        "update the README example from examples/basic.rs"
    );
}

#[test]
fn readme_example_matches_async() {
    let readme = include_str!("../README.md").replace("\r\n", "\n");
    let example = include_str!("../examples/async.rs").replace("\r\n", "\n");
    let snippet = readme
        .split_once("<!-- async-example:start -->\n```rust\n")
        .expect("README async example start marker")
        .1
        .split_once("```\n<!-- async-example:end -->")
        .expect("README async example end marker")
        .0;
    assert_eq!(
        snippet, example,
        "update the README example from examples/async.rs"
    );
}
