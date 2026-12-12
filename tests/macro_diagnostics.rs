use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn find_macro_library(dir: &Path) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_macro_library(&path) {
                return Some(found);
            }
        } else if path
            .file_name()?
            .to_string_lossy()
            .contains("pipeline_processing_macros")
            && matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("dll" | "so" | "dylib")
            )
        {
            return Some(path);
        }
    }
    None
}

#[test]
fn invalid_macro_input_reports_errors() {
    let exe = std::env::current_exe().unwrap();
    let debug = exe
        .ancestors()
        .find(|p| p.file_name().is_some_and(|s| s == "debug"))
        .unwrap();
    let library = find_macro_library(&debug.join("deps"))
        .or_else(|| find_macro_library(&debug.join("build").join("pipeline-processing-macros")))
        .expect("compiled procedural macro library");
    let cases = [
        (
            "#[depends_on(=)] fn f(_: &mut ()) {}",
            "expected identifier",
        ),
        (
            "#[depends_on(step::<u8>)] fn f(_: &mut ()) {}",
            "step paths cannot have generic arguments",
        ),
        ("#[depends_on()] struct S;", "expected `fn`"),
        (
            "#[depends_on()] fn f(_: &()) {}",
            "expected one &mut Context argument",
        ),
    ];
    for (input, message) in cases {
        let mut child = Command::new("rustc")
            .args([
                "--edition=2021",
                "--crate-type=lib",
                "--emit=metadata",
                "-",
                "--extern",
            ])
            .arg(format!("pipeline_processing_macros={}", library.display()))
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        write!(
            child.stdin.take().unwrap(),
            "use pipeline_processing_macros::depends_on; {input}"
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && error.contains(message),
            "{error}"
        );
    }
}
