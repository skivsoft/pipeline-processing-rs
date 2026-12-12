use pipeline_processing_macros::depends_on;

#[depends_on()]
fn invalid(_: &mut (), _: &mut ()) {}

fn main() {}
