//! Register functions with [`depends_on`] and run them in dependency order.
#![doc = include_str!("../README.md")]
#![doc = concat!("\n## Basic example\n\n```rust\n", include_str!("../examples/basic.rs"), "\n```\n")]
#![doc = concat!("\n## Async example\n\n```rust\n", include_str!("../examples/async.rs"), "\n```\n")]
use std::{
    any::{Any, TypeId},
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt,
    future::Future,
    pin::Pin,
};

pub use pipeline_processing_macros::depends_on;
#[doc(hidden)]
pub mod __private {
    pub use inventory;
}

/// The result returned by every pipeline step and runner.
///
/// `Ok(())` continues the pipeline. An error stops it and is returned to the
/// caller. The boxed error does not require `Send` or `Sync`.
pub type StepResult = Result<(), Box<dyn Error>>;

/// A boxed future that may borrow its step's context until the step completes.
///
/// This type is used by generated asynchronous step registrations. The
/// future is not required to be `Send`.
pub type StepFuture<'a> = Pin<Box<dyn Future<Output = StepResult> + 'a>>;

/// Metadata and execution adapter for a registered synchronous step.
///
/// Usually created by [`depends_on`], rather than constructed manually. Use
/// [`ordered_steps`] to inspect the registered steps for a context type.
pub struct Step {
    /// Function name used to identify the step within its context and kind.
    pub name: &'static str,
    /// Names of steps that must complete before this step runs.
    pub dependencies: &'static [&'static str],
    #[doc(hidden)]
    pub context_type: fn() -> TypeId,
    #[doc(hidden)]
    pub run: fn(&mut dyn Any) -> StepResult,
}
inventory::collect!(Step);

/// Metadata and execution adapter for a registered asynchronous step.
///
/// Usually created by [`depends_on`]. Use [`ordered_async_steps`] to inspect
/// the asynchronous steps registered for a context type.
pub struct AsyncStep {
    /// Function name used to identify the step within its context and kind.
    pub name: &'static str,
    /// Names of asynchronous steps that must complete before this step runs.
    pub dependencies: &'static [&'static str],
    #[doc(hidden)]
    pub context_type: fn() -> TypeId,
    #[doc(hidden)]
    pub run: for<'a> fn(&'a mut dyn Any) -> StepFuture<'a>,
}
inventory::collect!(AsyncStep);

/// An error discovered while validating a pipeline's dependency graph.
///
/// The message describes duplicate step names, unknown dependencies, or
/// cycles. Step functions may return other errors through [`StepResult`].
#[derive(Debug)]
pub struct PipelineError(
    /// A human-readable description of the error.
    pub String,
);
impl fmt::Display for PipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl Error for PipelineError {}
#[doc(hidden)]
pub fn context_mismatch(step: &str, expected: &str) -> Box<dyn Error> {
    Box::new(PipelineError(format!(
        "step '{step}' requires context {expected}"
    )))
}

/// Discover steps for `C` and validate and sort their dependency graph.
///
/// Only linked synchronous registrations with exactly this context type are
/// included. Each dependency precedes its dependent; the order of independent
/// steps is unspecified. An empty set produces an empty vector.
///
/// # Errors
///
/// Returns [`PipelineError`] for duplicate names, missing dependencies, or
/// cycles. This function does not execute any steps.
pub fn ordered_steps<C: 'static>() -> Result<Vec<&'static Step>, PipelineError> {
    let steps: Vec<_> = inventory::iter::<Step>
        .into_iter()
        .filter(|s| (s.context_type)() == TypeId::of::<C>())
        .collect();
    graph_sort(&steps)
}

/// Validate and topologically sort steps. The order of independent steps is unspecified.
///
/// Each dependency name must refer to a step in `steps`. The returned
/// references point to the supplied steps. Repeated dependencies are allowed.
/// Unlike [`ordered_steps`], this function does not discover registrations or
/// filter them by context.
///
/// # Errors
///
/// Returns [`PipelineError`] for duplicate step names, unknown dependencies,
/// or cycles.
pub fn graph_sort<'a>(steps: &[&'a Step]) -> Result<Vec<&'a Step>, PipelineError> {
    graph_sort_by(steps, |s| (s.name, s.dependencies))
}

/// Discover asynchronous steps for `C` and sort their dependency graph.
///
/// This is the asynchronous counterpart of [`ordered_steps`]. It inspects
/// only asynchronous registrations and does not execute them. The order of
/// independent steps is unspecified; no registrations produces an empty vector.
///
/// # Errors
///
/// Returns [`PipelineError`] for duplicate names, missing dependencies, or
/// cycles.
pub fn ordered_async_steps<C: 'static>() -> Result<Vec<&'static AsyncStep>, PipelineError> {
    let steps: Vec<_> = inventory::iter::<AsyncStep>
        .into_iter()
        .filter(|s| (s.context_type)() == TypeId::of::<C>())
        .collect();
    graph_sort_by(&steps, |s| (s.name, s.dependencies))
}

fn graph_sort_by<'a, T>(
    steps: &[&'a T],
    info: impl Fn(&T) -> (&'static str, &'static [&'static str]),
) -> Result<Vec<&'a T>, PipelineError> {
    let mut by_name = BTreeMap::new();
    for &step in steps {
        let (name, _) = info(step);
        if by_name.insert(name, step).is_some() {
            return Err(PipelineError(format!("duplicate step name: {}", name)));
        }
    }
    for step in by_name.values() {
        let (name, dependencies) = info(step);
        for dependency in dependencies {
            if !by_name.contains_key(dependency) {
                return Err(PipelineError(format!(
                    "step '{}' depends on unknown step '{}'",
                    name, dependency
                )));
            }
        }
    }
    let ordered: Vec<_> = by_name.values().copied().collect();
    let indices: BTreeMap<_, _> = ordered
        .iter()
        .enumerate()
        .map(|(i, s)| (info(s).0, i))
        .collect();
    let mut edges = vec![BTreeSet::new(); ordered.len()];
    for (index, step) in ordered.iter().enumerate() {
        for dependency in info(step).1 {
            edges[indices[dependency]].insert(index);
        }
    }
    let adjacency: Vec<Vec<usize>> = edges.iter().map(|e| e.iter().copied().collect()).collect();
    let graph = toposort_scc::IndexGraph::from_adjacency_list(&adjacency);
    match graph.toposort_or_scc() {
        Ok(indices) => Ok(indices.into_iter().map(|i| ordered[i]).collect()),
        Err(components) => {
            let mut names: Vec<_> = components
                .into_iter()
                .flatten()
                .map(|i| info(ordered[i]).0)
                .collect();
            names.sort_unstable();
            Err(PipelineError(format!(
                "step dependencies contain a cycle among: {}",
                names.join(", ")
            )))
        }
    }
}

/// Run asynchronous steps sequentially, stopping on the first failure.
///
/// Discovers only asynchronous steps registered for `C`, validates the graph,
/// then awaits each step before starting the next. If there are no matching
/// steps, it succeeds without changing the context. See the [crate-level
/// example](crate) for an async pipeline.
///
/// The caller must poll the returned future with an executor. The future is
/// not guaranteed to be `Send`. Dropping it cancels the current step, but
/// does not undo changes already made to the context.
///
/// # Errors
///
/// Returns a graph validation error or the first error returned by a step.
pub async fn run_async<C: 'static>(context: &mut C) -> StepResult {
    run_async_with(context, |_, _, _| {}).await
}

/// Run asynchronous steps, calling `before_step` before each step is polled.
///
/// The callback receives `(index, total, name)`, where `index` starts at zero
/// and `total` is the number of registered asynchronous steps for `C`. It is
/// called once just before each step starts, including a step that fails.
/// Graph validation happens before any callback. Like [`run_async`], this
/// function runs steps sequentially and requires the caller to drive its future.
///
/// # Errors
///
/// Returns a graph validation error or the first error returned by a step.
pub async fn run_async_with<C: 'static>(
    context: &mut C,
    mut before_step: impl FnMut(usize, usize, &str),
) -> StepResult {
    let steps = ordered_async_steps::<C>()?;
    for (index, step) in steps.iter().enumerate() {
        before_step(index, steps.len(), step.name);
        (step.run)(context).await?;
    }
    Ok(())
}

/// Run registered synchronous steps for the context, stopping on the first failure.
///
/// Steps are discovered and validated before execution. Each step completes
/// before its dependents start; the order of independent steps is unspecified.
/// If no steps match `C`, this returns `Ok(())` without changing the context.
///
/// # Errors
///
/// Returns a graph validation error or the first error returned by a step.
/// Changes already made to the context are not rolled back.
///
/// # Examples
///
/// ```
/// use pipeline_processing::{depends_on, run, StepResult};
/// #[derive(Default)]
/// struct Context(Vec<&'static str>);
/// #[depends_on()]
/// fn load(ctx: &mut Context) -> StepResult {
///     ctx.0.push("loaded");
///     Ok(())
/// }
/// let mut ctx = Context::default();
/// run(&mut ctx)?;
/// assert_eq!(ctx.0, ["loaded"]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn run<C: 'static>(context: &mut C) -> StepResult {
    run_with(context, |_, _, _| {})
}

/// Run the pipeline, calling `before_step` immediately before each step.
///
/// The callback receives `(index, total, name)`, where `index` is zero-based
/// and `total` is the number of registered synchronous steps for `C`. It runs
/// before each step, including one that returns an error. Graph validation
/// happens before any callback; see [`run`] for execution behavior.
///
/// # Errors
///
/// Returns a graph validation error or the first error returned by a step.
///
/// # Examples
///
/// ```
/// use pipeline_processing::{depends_on, run_with, StepResult};
/// struct Context;
/// #[depends_on()]
/// fn load(_: &mut Context) -> StepResult { Ok(()) }
/// let mut events = Vec::new();
/// run_with(&mut Context, |index, total, name| {
///     events.push((index, total, name.to_owned()));
/// })?;
/// assert_eq!(events, [(0, 1, "load".to_owned())]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn run_with<C: 'static>(
    context: &mut C,
    mut before_step: impl FnMut(usize, usize, &str),
) -> StepResult {
    let steps = ordered_steps::<C>()?;
    for (index, step) in steps.iter().enumerate() {
        before_step(index, steps.len(), step.name);
        (step.run)(context)?;
    }
    Ok(())
}
