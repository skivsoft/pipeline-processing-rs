use pipeline_processing::{depends_on, StepResult};

#[derive(Default)]
struct Context {
    events: Vec<&'static str>,
}

#[depends_on()]
fn initial_step(ctx: &mut Context) -> StepResult {
    ctx.events.push("initial");
    Ok(())
}

#[depends_on(initial_step)]
fn next_step(ctx: &mut Context) -> StepResult {
    ctx.events.push("next");
    Ok(())
}

#[depends_on(next_step)]
fn show_events(context: &mut Context) -> StepResult {
    for event in &context.events {
        println!("{event}");
    }
    Ok(())
}

fn main() -> StepResult {
    let mut ctx = Context::default();
    pipeline_processing::run_with(&mut ctx, |index, total, name| {
        if index > 0 {
            println!();
        }
        println!("[Step {} of {}]: {}", index + 1, total, name);
    })?;
    assert_eq!(ctx.events, ["initial", "next"]);
    Ok(())
}
