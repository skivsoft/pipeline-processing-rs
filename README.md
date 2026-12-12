# pipeline-processing

Build a pipeline from synchronous or asynchronous functions that share a context. Declare which steps depend on others, and the runner executes them in order. Independent steps can run in any order. The pipeline stops at the first error.

Add the crate to your project:

```toml
[dependencies]
pipeline-processing = "0.1"
```

<!-- basic-example:start -->
```rust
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
```
<!-- basic-example:end -->

Run the [example](examples/basic.rs) with `cargo run --example basic`.

`run_with` calls the supplied callback immediately before each step, with its zero-based index, the total number of steps, and its name. Use `run` instead if you don't need progress reporting.

Each step must be a free function that takes `&mut Context` and returns `StepResult`. Its dependencies must also use `#[depends_on]`, the same context type, and the same sync or async kind. You can use visible module paths such as `module::initial_step`, but not aliases for individual steps. Step names must be unique for each context type and step kind, even across modules.

The runner checks for cycles and missing steps at runtime. It runs all linked steps for the context, so include their modules in your build. The crate uses `inventory` to find steps; see its documentation for WebAssembly and dynamic library limitations. The dependency must be named `pipeline_processing` in Cargo.

## Asynchronous steps

Declare `async fn` steps with the same attribute and call `run_async_with` inside an async context to report progress. This example uses Tokio (with its `rt`, `macros`, and `time` features) to simulate a service request while other work runs:

<!-- async-example:start -->
```rust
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
```
<!-- async-example:end -->

Run the [async example](examples/async.rs) with `cargo run --example async`.

The example runs both futures on one thread; the pipeline steps themselves still run in dependency order. Supply your own async executor; this crate does not start threads or depend on Tokio. Async steps run one at a time and can borrow the context across `.await`. Their futures are boxed, and neither the futures nor `StepResult` are guaranteed to be `Send`. Dropping the runner future cancels the current step, but keeps any changes it already made to the context. Use `run_async_with` to report progress before each step.

An unknown dependency fails to compile:

```compile_fail
use pipeline_processing::{depends_on, StepResult};
struct Context;
#[depends_on(missing)]
fn step(_: &mut Context) -> StepResult { Ok(()) }
```

Dependencies must be annotated steps:

```compile_fail
use pipeline_processing::{depends_on, StepResult};
struct Context;
fn ordinary(_: &mut Context) -> StepResult { Ok(()) }
#[depends_on(ordinary)]
fn step(_: &mut Context) -> StepResult { Ok(()) }
```

Dependencies must use the same context:

```compile_fail
use pipeline_processing::{depends_on, StepResult};
struct FirstContext;
struct SecondContext;
#[depends_on()]
fn first(_: &mut FirstContext) -> StepResult { Ok(()) }
#[depends_on(first)]
fn second(_: &mut SecondContext) -> StepResult { Ok(()) }
```

Async dependencies must use the same context:

```compile_fail
use pipeline_processing::{depends_on, StepResult};
struct A; struct B;
#[depends_on()]
async fn first(_: &mut A) -> StepResult { Ok(()) }
#[depends_on(first)]
async fn second(_: &mut B) -> StepResult { Ok(()) }
```

Sync and async steps cannot depend on each other:

```compile_fail
use pipeline_processing::{depends_on, StepResult};
struct Context;
#[depends_on()]
fn sync_step(_: &mut Context) -> StepResult { Ok(()) }
#[depends_on(sync_step)]
async fn async_step(_: &mut Context) -> StepResult { Ok(()) }
```

```compile_fail
use pipeline_processing::{depends_on, StepResult};
struct Context;
#[depends_on()]
async fn async_step(_: &mut Context) -> StepResult { Ok(()) }
#[depends_on(async_step)]
fn sync_step(_: &mut Context) -> StepResult { Ok(()) }
```

Licensed under either the MIT License or the Apache License, Version 2.0, at your option.
