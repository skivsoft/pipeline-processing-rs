use pipeline_processing::{depends_on, graph_sort, ordered_steps, run, Step, StepResult};
use std::any::{Any, TypeId};

#[derive(Default)]
struct Context(Vec<&'static str>);
#[depends_on()]
fn first(c: &mut Context) -> StepResult {
    c.0.push("first");
    Ok(())
}
#[depends_on(first)]
fn second(c: &mut Context) -> StepResult {
    c.0.push("second");
    Ok(())
}
#[depends_on(second)]
fn third(c: &mut Context) -> StepResult {
    c.0.push("third");
    Ok(())
}

struct Other;
#[depends_on()]
fn other(_: &mut Other) -> StepResult {
    Ok(())
}

#[test]
fn discovers_and_runs_only_matching_context_in_dependency_order() {
    assert_eq!(
        ordered_steps::<Context>()
            .unwrap()
            .iter()
            .map(|s| s.name)
            .collect::<Vec<_>>(),
        ["first", "second", "third"]
    );
    let mut context = Context::default();
    run(&mut context).unwrap();
    assert_eq!(context.0, ["first", "second", "third"]);
}

#[test]
fn generated_adapters_reject_wrong_context_types() {
    let sync_step = ordered_steps::<Context>().unwrap()[0];
    let mut wrong = Other;
    let error = (sync_step.run)(&mut wrong).unwrap_err().to_string();
    assert!(error.contains(sync_step.name));
    assert!(error.contains(std::any::type_name::<Context>()));

    let async_step = pipeline_processing::ordered_async_steps::<AsyncContext>().unwrap()[0];
    let error = block_on((async_step.run)(&mut wrong))
        .unwrap_err()
        .to_string();
    assert!(error.contains(async_step.name));
    assert!(error.contains(std::any::type_name::<AsyncContext>()));
}

struct InvalidSyncGraph;
struct InvalidAsyncGraph;

#[depends_on()]
fn duplicate(_: &mut InvalidSyncGraph) -> StepResult {
    Ok(())
}

#[depends_on()]
async fn async_duplicate(_: &mut InvalidAsyncGraph) -> StepResult {
    Ok(())
}

pipeline_processing::__private::inventory::submit! {
    Step {
        name: "duplicate",
        dependencies: &[],
        context_type: TypeId::of::<InvalidSyncGraph>,
        run: noop,
    }
}

pipeline_processing::__private::inventory::submit! {
    pipeline_processing::AsyncStep {
        name: "async_duplicate",
        dependencies: &[],
        context_type: TypeId::of::<InvalidAsyncGraph>,
        run: |_| Box::pin(async { Ok(()) }),
    }
}

#[test]
fn runners_report_invalid_graph_before_calling_steps() {
    assert!(run(&mut InvalidSyncGraph)
        .unwrap_err()
        .to_string()
        .contains("duplicate step name: duplicate"));
    assert!(block_on(pipeline_processing::run_async(&mut InvalidAsyncGraph))
        .unwrap_err()
        .to_string()
        .contains("duplicate step name: async_duplicate"));
    let mut called = false;
    let error =
        pipeline_processing::run_with(&mut InvalidSyncGraph, |_, _, _| called = true).unwrap_err();
    assert!(error.to_string().contains("duplicate step name: duplicate"));
    assert!(!called);

    let error = block_on(pipeline_processing::run_async_with(
        &mut InvalidAsyncGraph,
        |_, _, _| called = true,
    ))
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("duplicate step name: async_duplicate"));
    assert!(!called);
}

fn noop(_: &mut dyn Any) -> StepResult {
    Ok(())
}
fn context_type() -> TypeId {
    TypeId::of::<Context>()
}
fn step(name: &'static str, dependencies: &'static [&'static str]) -> Step {
    Step {
        name,
        dependencies,
        context_type,
        run: noop,
    }
}
#[test]
fn rejects_invalid_graphs() {
    let a = step("a", &["missing"]);
    assert!(graph_sort(&[&a])
        .err()
        .unwrap()
        .to_string()
        .contains("unknown step"));
    let a = step("a", &["b"]);
    let b = step("b", &["a"]);
    assert!(graph_sort(&[&a, &b])
        .err()
        .unwrap()
        .to_string()
        .contains("cycle"));
    let duplicate = step("a", &[]);
    assert!(graph_sort(&[&a, &duplicate])
        .err()
        .unwrap()
        .to_string()
        .contains("duplicate"));
}

#[test]
fn reports_cycle_members_without_blocked_dependents() {
    let a = step("a", &["b"]);
    let b = step("b", &["a"]);
    let blocked = step("blocked", &["a"]);
    let error = graph_sort(&[&blocked, &b, &a]).err().unwrap();
    assert_eq!(
        error.to_string(),
        "step dependencies contain a cycle among: a, b"
    );
}

#[test]
fn orders_dependencies_before_steps_without_ordering_independent_steps() {
    let a = step("a", &["b", "b"]);
    let b = step("b", &[]);
    let c = step("c", &[]);
    let order: Vec<_> = graph_sort(&[&c, &a, &b])
        .unwrap()
        .iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(order.len(), 3);
    assert!(
        order.iter().position(|name| *name == "b") < order.iter().position(|name| *name == "a")
    );
    assert!(order.contains(&"c"));
}

#[derive(Default)]
struct FailureContext(Vec<&'static str>);
#[depends_on()]
fn fail(c: &mut FailureContext) -> StepResult {
    c.0.push("fail");
    Err(std::io::Error::other("failure").into())
}
#[depends_on(fail)]
fn never(c: &mut FailureContext) -> StepResult {
    c.0.push("never");
    Ok(())
}
#[test]
fn stops_after_failure() {
    let mut context = FailureContext::default();
    assert!(run(&mut context).is_err());
    assert_eq!(context.0, ["fail"]);
}

mod qualified {
    use super::{depends_on, StepResult};

    #[derive(Default)]
    pub struct QualifiedContext(pub Vec<&'static str>);

    pub mod prerequisite {
        use super::{depends_on, QualifiedContext, StepResult};

        #[depends_on()]
        pub fn load(context: &mut QualifiedContext) -> StepResult {
            context.0.push("load");
            Ok(())
        }
    }

    #[depends_on(prerequisite::load)]
    fn finish(context: &mut QualifiedContext) -> StepResult {
        context.0.push("finish");
        Ok(())
    }
}

#[test]
fn resolves_qualified_step_paths() {
    let mut context = qualified::QualifiedContext::default();
    run(&mut context).unwrap();
    assert_eq!(context.0, ["load", "finish"]);
}

// This tiny executor is only for the test: production callers choose their own.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::{
        sync::Arc,
        task::{Context, Poll, Wake, Waker},
    };
    struct WakeThread(std::thread::Thread);
    impl Wake for WakeThread {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(WakeThread(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

#[derive(Default)]
struct AsyncContext(Vec<&'static str>);

#[depends_on()]
async fn async_first(context: &mut AsyncContext) -> StepResult {
    let mut yielded = false;
    std::future::poll_fn(|cx| {
        if yielded {
            std::task::Poll::Ready(())
        } else {
            yielded = true;
            cx.waker().wake_by_ref();
            std::task::Poll::Pending
        }
    })
    .await;
    context.0.push("first");
    Ok(())
}

#[depends_on(async_first)]
async fn async_second(context: &mut AsyncContext) -> StepResult {
    context.0.push("second");
    Ok(())
}

// A synchronous registration for the same context belongs to a separate graph.
#[depends_on()]
fn sync_same_context(context: &mut AsyncContext) -> StepResult {
    context.0.push("sync");
    Ok(())
}

#[test]
fn async_runner_awaits_steps_in_order_and_separates_step_kinds() {
    let mut context = AsyncContext::default();
    let mut observed = Vec::new();
    block_on(pipeline_processing::run_async_with(
        &mut context,
        |i, n, name| {
            observed.push((i, n, name.to_owned()));
        },
    ))
    .unwrap();
    assert_eq!(context.0, ["first", "second"]);
    assert_eq!(
        observed,
        [(0, 2, "async_first".into()), (1, 2, "async_second".into())]
    );
    run(&mut context).unwrap();
    assert_eq!(context.0, ["first", "second", "sync"]);
}

#[derive(Default)]
struct AsyncFailure(Vec<&'static str>);
#[depends_on()]
async fn async_fail(context: &mut AsyncFailure) -> StepResult {
    context.0.push("fail");
    Err(std::io::Error::other("failure").into())
}
#[depends_on(async_fail)]
async fn async_never(context: &mut AsyncFailure) -> StepResult {
    context.0.push("never");
    Ok(())
}
#[test]
fn async_runner_stops_after_failure() {
    let mut context = AsyncFailure::default();
    assert!(block_on(pipeline_processing::run_async(&mut context)).is_err());
    assert_eq!(context.0, ["fail"]);
}
