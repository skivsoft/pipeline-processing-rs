#[test]
fn rejects_invalid_step_declarations() {
    let tests = trybuild::TestCases::new();
    tests.compile_fail("tests/ui/*.rs");
}
