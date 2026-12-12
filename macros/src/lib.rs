// A procedural macro runs while its caller is being compiled. It receives Rust
// syntax as tokens and returns more tokens for the compiler to compile.
// Cargo enables this special kind of library with `proc-macro = true`.
use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{parse::Parser, punctuated::Punctuated, FnArg, ItemFn, Path, Token, Type};

fn validate_dependency(path: &Path) -> syn::Result<()> {
    let segment = path.segments.last().expect("a path has a segment");
    if !matches!(segment.arguments, syn::PathArguments::None) {
        return Err(syn::Error::new_spanned(
            path,
            "step paths cannot have generic arguments",
        ));
    }
    Ok(())
}

fn context_type(function: &ItemFn) -> syn::Result<&Type> {
    match function.sig.inputs.first() {
        Some(FnArg::Typed(arg)) if function.sig.inputs.len() == 1 => match &*arg.ty {
            Type::Reference(reference) if reference.mutability.is_some() => Ok(&reference.elem),
            _ => Err(syn::Error::new_spanned(
                &arg.ty,
                "expected one &mut Context argument",
            )),
        },
        _ => Err(syn::Error::new_spanned(
            &function.sig,
            "expected one &mut Context argument",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_dependency_paths() {
        assert!(validate_dependency(&syn::parse_str("module::step").unwrap()).is_ok());
        assert!(validate_dependency(&syn::parse_str("step::<u8>").unwrap()).is_err());
    }

    #[test]
    fn validates_context_argument() {
        for (source, valid) in [
            ("fn step(_: &mut Context) {}", true),
            ("fn step(_: &Context) {}", false),
            ("fn step(_: Context) {}", false),
            ("fn step() {}", false),
            ("fn step(_: &mut Context, _: &mut Context) {}", false),
        ] {
            let function = syn::parse_str(source).unwrap();
            assert_eq!(context_type(&function).is_ok(), valid, "{source}");
        }
    }

    #[test]
    fn rejects_invalid_macro_input() {
        let valid_function = quote!(
            fn step(_: &mut Context) {}
        );
        for (args, function, message) in [
            (
                quote!(step::<u8>),
                valid_function.clone(),
                "step paths cannot have generic arguments",
            ),
            (
                quote!(),
                quote!(
                    fn step(_: &Context) {}
                ),
                "expected one &mut Context argument",
            ),
            (quote!(=), valid_function.clone(), "expected identifier"),
            (
                quote!(),
                quote!(
                    struct Step;
                ),
                "expected `fn`",
            ),
        ] {
            let error = expand(args, function).unwrap_err();
            assert!(error.to_string().contains(message), "{error}");
        }
    }
}

/// Registers a synchronous or asynchronous function as a pipeline step.
///
/// Apply `#[depends_on()]` to a step without prerequisites, or provide
/// comma-separated function paths, as in `#[depends_on(load, validate)]`.
/// Dependencies must also have this attribute and must accept the same
/// context type. A synchronous step can depend only on synchronous steps;
/// an asynchronous step can depend only on asynchronous steps. The compiler
/// checks these requirements.
///
/// The function must be a free function accepting one mutable reference to a
/// concrete context and returning `pipeline_processing::StepResult`. Its
/// name must be unique among steps of the same kind and context, including
/// steps in different modules. Qualified dependency paths are supported if
/// visible; importing an individual step under an alias is not supported.
/// The dependency on the main crate must be named `pipeline_processing`.
///
/// Steps are collected from linked registrations and their dependency graph
/// is validated when the corresponding runner is called. The order of
/// independent steps is unspecified. For complete synchronous and asynchronous
/// examples, see the `pipeline-processing` crate documentation.
#[proc_macro_attribute]
pub fn depends_on(args: TokenStream, input: TokenStream) -> TokenStream {
    expand(args.into(), input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand(
    args: proc_macro2::TokenStream,
    input: proc_macro2::TokenStream,
) -> syn::Result<proc_macro2::TokenStream> {
    // `args` contains the tokens inside the attribute's parentheses, while
    // `input` contains the entire function to which the attribute is attached.
    // Parse a comma-separated list of Rust paths, allowing a trailing comma.
    let dependencies = Punctuated::<Path, Token![,]>::parse_terminated.parse2(args)?;
    let dependencies: Vec<_> = dependencies.into_iter().collect();
    let mut markers = Vec::new();
    let mut dependency_names = Vec::new();
    for path in &dependencies {
        let mut marker = path.clone();
        let segment = marker.segments.last_mut().expect("a path has a segment");
        validate_dependency(path)?;
        dependency_names.push(segment.ident.to_string());
        segment.ident = format_ident!("__pipeline_step_marker_{}", segment.ident);
        markers.push(marker);
    }
    // Parse the annotated item as a function and build a unique wrapper name
    // from its identifier, e.g. `load` becomes `__pipeline_step_load`.
    let function: ItemFn = syn::parse2(input)?;
    let name = &function.sig.ident;
    let wrapper = format_ident!("__pipeline_step_{}", name);
    let marker = format_ident!("__pipeline_step_marker_{}", name);
    let typed_wrapper = format_ident!("__pipeline_step_typed_{}", name);
    let visibility = &function.vis;
    // Extract the type T from the single argument `&mut T`. The generated
    // wrapper needs T to recover the concrete context from `dyn Any` later.
    // This checks the argument's shape; the generated Rust is type-checked
    // by the compiler, including the function's return type.
    let context = context_type(&function)?;
    // Async functions have distinct future types. Box each future behind one
    // borrowing signature so it can be stored in a common registry.
    // Different marker signatures also make sync/async dependencies mismatch.
    let (marker_type, marker_value, typed_adapter, wrapper_body, step_type) = if function
        .sig
        .asyncness
        .is_some()
    {
        (
            quote!(for<'a> fn(&'a mut #context) -> ::pipeline_processing::StepFuture<'a>),
            quote!(#typed_wrapper),
            quote! {
                fn #typed_wrapper(context: &mut #context) -> ::pipeline_processing::StepFuture<'_> {
                    ::std::boxed::Box::pin(#name(context))
                }
            },
            quote! {
                fn #wrapper(context: &mut dyn ::std::any::Any) -> ::pipeline_processing::StepFuture<'_> {
                    ::std::boxed::Box::pin(async move {
                        let context = context.downcast_mut::<#context>().ok_or_else(||
                            ::pipeline_processing::context_mismatch(stringify!(#name), ::std::any::type_name::<#context>()))?;
                        #name(context).await
                    })
                }
            },
            quote!(::pipeline_processing::AsyncStep),
        )
    } else {
        (
            quote!(fn(&mut #context) -> ::pipeline_processing::StepResult),
            quote!(#name),
            quote!(),
            quote! {
                fn #wrapper(context: &mut dyn ::std::any::Any) -> ::pipeline_processing::StepResult {
                    let context = context.downcast_mut::<#context>().ok_or_else(||
                        ::pipeline_processing::context_mismatch(stringify!(#name), ::std::any::type_name::<#context>()))?;
                    #name(context)
                }
            },
            quote!(::pipeline_processing::Step),
        )
    };
    // quote! builds Rust tokens. `#name` inserts a parsed value, and
    // Repetition inserts each dependency and its generated marker.
    // The original function is retained, followed by a uniform wrapper and
    // an inventory registration that makes the step discoverable at runtime.
    Ok(quote! {
        #function
        // A dependency must refer both to the function and to the marker that
        // #[depends_on] created beside it. Both must accept this context type.
        // The marker follows the function's visibility for cross-module paths.
        #typed_adapter
        #[doc(hidden)]
        #[allow(non_upper_case_globals)]
        #visibility const #marker: #marker_type = #marker_value;
        const _: () = {
            #(let _ = #dependencies;
              let _: #marker_type = #markers;)*
        };
        #[doc(hidden)]
        #wrapper_body
        // inventory collects these submissions across the compiled program.
        // TypeId lets the pipeline select steps for the requested context type.
        ::pipeline_processing::__private::inventory::submit! {
            #step_type {
                name: stringify!(#name),
                dependencies: &[#(#dependency_names),*],
                context_type: ::std::any::TypeId::of::<#context>,
                run: #wrapper,
            }
        }
    })
}
