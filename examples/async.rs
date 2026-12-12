use pipeline_processing::{depends_on, StepResult};
use std::time::Duration;

#[derive(Default)]
struct Context {
    records: Vec<&'static str>,
}

#[depends_on()]
async fn fetch_records(ctx: &mut Context) -> StepResult {
    // Simulate waiting for a remote service.
    tokio::time::sleep(Duration::from_millis(100)).await;
    ctx.records.extend(["alpha", "beta"]);
    Ok(())
}

#[depends_on(fetch_records)]
async fn process_records(ctx: &mut Context) -> StepResult {
    ctx.records.sort_unstable();
    Ok(())
}

#[depends_on(process_records)]
async fn show_events(ctx: &mut Context) -> StepResult {
    for record in &ctx.records {
        println!("{record}");
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> StepResult {
    let mut ctx = Context::default();
    let pipeline = pipeline_processing::run_async_with(&mut ctx, |index, total, name| {
        if index > 0 {
            println!();
        }
        println!("[Step {} of {}]: {}", index + 1, total, name);
    });
    let other_work = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        println!("Other work runs while the pipeline waits for the service");
    };

    let (result, ()) = tokio::join!(pipeline, other_work);
    result?;
    assert_eq!(ctx.records, ["alpha", "beta"]);
    Ok(())
}
