use pipeline_processing_macros::depends_on;

#[depends_on(step::<u8>)]
fn invalid(_: &mut ()) {}

fn main() {}
