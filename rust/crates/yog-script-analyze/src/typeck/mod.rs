//! The type checker: each expression's type found, and what doesn't fit
//! reported — a value of one type where another is wanted, `null` where it
//! can't be, a member a type doesn't have, a call that doesn't match, a
//! game class of the other side. The game's types come from the class
//! index of a targeted version (C#'s names over Java's); what neither the
//! source nor the index knows (the library's) is not checked yet.

mod arrays;
mod attributes;
mod awaits;
mod betterness;
mod bits;
mod builtin;
mod callees;
mod calls;
mod collections;
pub mod commands;
mod completion;
mod completion_names;
mod constraints;
mod content;
mod content_ids;
mod context;
mod copy;
mod ctors;
mod decls;
mod delegates;
mod exchange;
mod exprs;
mod game;
mod generics;
mod groups;
mod implementations;
mod indexers;
mod inherit;
mod iterators;
mod lambdas;
mod lineage;
mod list_patterns;
mod macro_calls;
mod members;
mod messages;
mod method_implementations;
mod model;
mod mutation;
mod names;
mod nulls;
mod object_contract;
mod operators;
pub use object_contract::{
    ObjectClassSlots, ObjectInterface, ObjectInterfaceSlots, ObjectInterfaceTemplate, ObjectMember,
    ObjectMemberKind, ObjectMethodDeclaration, ObjectMethodSlot, ObjectPass, ObjectTypeParameter,
    ObjectVariance, describe_object_class_slots, describe_object_interface,
    describe_object_interface_identity, describe_object_interface_slots,
    describe_object_interface_template,
};
mod overloads;
mod own;
mod passing;
mod pick;
mod required;
mod saved;
mod saved_task;
mod shapes;
mod signature;
mod stmts;
pub(crate) mod surface;
mod templates;
mod threads;
mod tuples;
mod types;
mod variance;
mod variants;
mod written;

use std::collections::HashMap;
use std::sync::Arc;

pub(crate) use completion::complete_members;
pub use content::content_path;
pub use iterators::{body_yields, item_of};
pub use list_patterns::list_item;
pub use model::Type;
pub use nulls::leaves;
pub(crate) use signature::signature_help;
pub use templates::{MessageTemplate, holes};
pub use types::{
    InterfaceLoan, InterfaceMethodSlot, Message, MethodUse, OperatorUse, Quoted, Types,
};

use crate::ast::File;
use crate::index::{ClassIndex, Lookup, Side};
use own::OwnTypes;
use yog_analysis::Report;

/// A local or a parameter: its type, and whether it's read-only.
struct Slot {
    ty: Type,
    fixed: bool,
    binding: Option<usize>,
}

pub(crate) struct Checker<'r, 's, 'i> {
    report: &'r mut Report<'s>,
    lookup: Option<Lookup<'i>>,
    own: OwnTypes,
    /// Locals and parameters, innermost scope last.
    scopes: Vec<HashMap<String, Slot>>,
    /// The code is a `readonly` member's: `this` is lent read-only.
    /// The members being checked are a content declaration's: its
    /// properties its kind's (`content.rs`).
    in_content: bool,
    readonly_this: bool,
    constructing: bool,
    /// The type whose members the code is in (`this`).
    this: Option<Type>,
    /// Lexical declaring type, not an extension receiver.
    access_owner: Option<own::TypeKey>,
    /// The side the code runs on.
    side: Side,
    /// What a `return` in the code must give (`None`: not in a method).
    returns: Option<Type>,
    /// An iterator's item type, while its body is checked (`yield`).
    yields: Option<Type>,
    /// What the `switch` statements around the code match, innermost last.
    switched: Vec<Type>,
    /// The type being checked owns state: its members may be `saved` (`saved.rs`).
    state_owner: bool,
    /// While a lambda's result is inferred: what its `return`s give.
    inferred: Option<Vec<Type>>,
    /// The file's `using` directives.
    directives: Arc<names::Directives>,
    alias_stack: Vec<(Arc<names::Directives>, String)>,
    /// The namespace the code is in.
    ns: Vec<String>,
    /// A `.yns`: the game's classes reachable.
    nanites: bool,
    /// Its mod says it sends to the server.
    to_server: bool,
    /// The mod's content files, each (kind, id); `None`: not known.
    content: Option<Vec<(String, String)>>,
    /// The type parameters in scope, innermost last.
    type_params: Vec<generics::Bound>,
    /// Each expression's type found.
    types: Types,
    /// Editor ranges can originate only from these nodes in the current AST.
    written_types: Option<&'i std::collections::HashSet<usize>>,
    /// Each own type's bases, typed.
    bases: lineage::Bases,
    /// Each declared delegate's signature, typed.
    delegates: delegates::Delegates,
    /// Each type's operators, typed.
    operators: operators::Operators,
    /// The lambdas being checked, innermost last: each by its expression,
    /// and the scopes outside it (a local of one of those it captures).
    lambdas: Vec<(usize, usize)>,
    /// Scope floors of local functions, whose enclosing bindings they can capture.
    local_function_floors: Vec<usize>,
    /// The `unsafe` blocks the code is in: the threads checks skipped.
    unsafe_code: usize,
    /// The type parameters' `where` constraints in scope, innermost last.
    constraints: Vec<constraints::Constraints>,
    /// Constraints are being checked (a bound's own type isn't, again).
    meeting: bool,
    /// The names known not null (`nulls.rs`), each with how many scopes
    /// deep it was proven: it holds for locals of the scopes outside that.
    non_null: Vec<(usize, String)>,
    /// The local functions in reach, each with how many scopes deep its
    /// block is (`stmts.rs`).
    local_fns: Vec<(usize, crate::ast::Method)>,
    /// An index's arguments are being checked: `^n` counts from the end.
    indexing: bool,
    member_probe: Option<crate::completion::MemberProbe>,
    signature_probe: Option<crate::signature::Probe>,
}

/// What a source may reach: the game's classes (a `.yns`), sending to the
/// server (its mod says so).
pub(crate) struct Allowed {
    pub nanites: bool,
    pub to_server: bool,
    /// The mod's content files, each (kind, id), when known: what its
    /// content declarations bind to.
    pub content: Option<Vec<(String, String)>>,
}

/// The built-in type its keyword names (`i32`, `string`): the one table
/// of them, for whatever lowers types too.
pub fn builtin_type(word: &str) -> Option<Type> {
    builtin::by_word(word)
}

/// The built-in type `System`'s type `name` is (`Int32` is `i32`, `Void`
/// `void`): the same table read the other way.
pub fn system_type(name: &str) -> Option<Type> {
    builtin::by_system_name(name)
        .or_else(|| content_ids::content_id_kind(name).map(|k| Type::Content(k.to_string())))
}

/// A built-in type's type in `System` (`string`'s `String`), which a
/// `[Host]` declaration gives its members.
pub fn system_name(t: &Type) -> Option<&'static str> {
    builtin::system_name(t)
}

/// `file`'s types checked against `index` (a targeted version's) and its
/// project's `others`, what doesn't fit reported.
pub(crate) fn check<'d>(
    file: &'d File,
    allowed: Allowed,
    (index, others): (Option<&ClassIndex>, &[&'d [crate::ast::Decl]]),
    report: &mut Report<'_>,
    written_types: Option<&std::collections::HashSet<usize>>,
    implementation: Option<(&str, crate::Navigation)>,
) -> Types {
    check_with_editor(
        file,
        allowed,
        (index, others),
        report,
        written_types.map_or(Editor::None, |written| {
            Editor::Semantics(written, implementation)
        }),
    )
    .0
}

/// Recover proven attribute metadata from parsed declaration headers only.
/// Never walk a malformed method body or add its speculative diagnostics.
pub(crate) fn attribute_semantics<'d>(
    file: &'d File,
    allowed: Allowed,
    (index, others): (Option<&ClassIndex>, &[&'d [crate::ast::Decl]]),
    report: &mut Report<'_>,
    written: &std::collections::HashSet<usize>,
) -> Types {
    check_with_editor(
        file,
        allowed,
        (index, others),
        report,
        Editor::AttributeRecovery(written),
    )
    .0
}

enum Editor<'a> {
    AttributeRecovery(&'a std::collections::HashSet<usize>),
    None,
    Semantics(
        &'a std::collections::HashSet<usize>,
        Option<(&'a str, crate::Navigation)>,
    ),
    Completion(crate::completion::MemberProbe),
    Signature(&'a mut crate::signature::Probe),
    ObjectContract(&'a mut object_contract::Probe),
}

fn check_with_editor<'d>(
    file: &'d File,
    allowed: Allowed,
    (index, others): (Option<&ClassIndex>, &[&'d [crate::ast::Decl]]),
    report: &mut Report<'_>,
    editor: Editor<'_>,
) -> (Types, Option<Vec<crate::CompletionName>>) {
    let recover_attributes = matches!(&editor, Editor::AttributeRecovery(_));
    let (written_types, member_probe, signature, implementation, object_probe) = match editor {
        Editor::AttributeRecovery(written) => (Some(written), None, None, None, None),
        Editor::None => (None, None, None, None, None),
        Editor::Semantics(written, query) => (Some(written), None, None, query, None),
        Editor::Completion(probe) => (None, Some(probe), None, None, None),
        Editor::Signature(probe) => (None, None, Some(probe), None, None),
        Editor::ObjectContract(probe) => (None, None, None, None, Some(probe)),
    };
    let mut own = OwnTypes::collect_project(
        &crate::system::DECLS,
        others,
        &file.decls,
        written_types.is_some(),
        member_probe.is_some(),
    );
    let editor = written_types.is_some();
    for (index, decls) in others.iter().enumerate() {
        own.extensions(
            decls,
            editor.then_some(crate::semantic::SymbolSource::Other(index)),
        );
    }
    own.extensions(
        &file.decls,
        editor.then_some(crate::semantic::SymbolSource::Current),
    );
    let collections = crate::CollectionKinds::resolve(|name, arity| {
        own.get(name, arity).is_some_and(|ty| ty.library)
            && own
                .namespaces
                .get(name)
                .is_some_and(|ns| ns == &yog_script_ids::system::COLLECTIONS_GENERIC)
    });
    let library_di_scope = own
        .get(yog_script_ids::system::DI_SCOPE, 0)
        .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::DI_SCOPE)
            .is_some_and(|ns| {
                ns.iter()
                    .map(String::as_str)
                    .eq(yog_script_ids::system::DEPENDENCY_INJECTION)
            })
        && own
            .get(yog_script_ids::system::SHARED, 1)
            .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::SHARED)
            .is_some_and(|ns| ns == &[yog_script_ids::system::ROOT]);
    let library_di_builder = library_di_scope
        && [
            (yog_script_ids::system::DI_BUILDER, 0),
            (yog_script_ids::system::DI_LIFETIME, 0),
            (yog_script_ids::system::DI_DEPENDENCIES, 0),
            (yog_script_ids::system::DI_DEPENDENCY, 1),
        ]
        .into_iter()
        .all(|(name, arity)| {
            own.get(name, arity).is_some_and(|ty| ty.library)
                && own.namespaces.get(name).is_some_and(|ns| {
                    ns.iter()
                        .map(String::as_str)
                        .eq(yog_script_ids::system::DEPENDENCY_INJECTION)
                })
        });
    let library_registry = own
        .get(yog_script_ids::system::REGISTRY, 0)
        .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::REGISTRY)
            .is_some_and(|ns| ns == &[yog_script_ids::system::YOG_ROOT]);
    let library_tasks = [0, 1].into_iter().all(|arity| {
        own.get(yog_script_ids::system::TASK, arity)
            .is_some_and(|ty| ty.library)
    }) && own
        .namespaces
        .get(yog_script_ids::system::TASK)
        .is_some_and(|ns| {
            ns.iter()
                .map(String::as_str)
                .eq(yog_script_ids::system::THREADING_TASKS)
        });
    let library_semaphore = library_tasks
        && own
            .get(yog_script_ids::system::SEMAPHORE, 0)
            .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::SEMAPHORE)
            .is_some_and(|ns| {
                ns.iter()
                    .map(String::as_str)
                    .eq(yog_script_ids::system::THREADING)
            });

    let library_signal = library_tasks
        && own
            .get(yog_script_ids::system::SIGNAL, 0)
            .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::SIGNAL)
            .is_some_and(|ns| {
                ns.iter()
                    .map(String::as_str)
                    .eq(yog_script_ids::system::THREADING)
            });
    let library_countdown = library_tasks
        && own
            .get(yog_script_ids::system::COUNTDOWN, 0)
            .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::COUNTDOWN)
            .is_some_and(|ns| {
                ns.iter()
                    .map(String::as_str)
                    .eq(yog_script_ids::system::THREADING)
            });
    let library_completion_sources = library_tasks
        && [0, 1].into_iter().all(|arity| {
            own.get(yog_script_ids::system::TASK_COMPLETION_SOURCE, arity)
                .is_some_and(|ty| ty.library)
        })
        && own
            .namespaces
            .get(yog_script_ids::system::TASK_COMPLETION_SOURCE)
            .is_some_and(|ns| {
                ns.iter()
                    .map(String::as_str)
                    .eq(yog_script_ids::system::THREADING_TASKS)
            });
    let library_error = own
        .get(yog_script_ids::system::ERROR, 0)
        .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::ERROR)
            .is_some_and(|ns| ns == &[yog_script_ids::system::ROOT]);
    let library_time_span = own
        .get(yog_script_ids::system::TIME_SPAN, 0)
        .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::TIME_SPAN)
            .is_some_and(|ns| ns == &[yog_script_ids::system::ROOT]);
    let library_cancellation_token = own
        .get(yog_script_ids::system::CANCELLATION_TOKEN, 0)
        .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::CANCELLATION_TOKEN)
            .is_some_and(|ns| {
                ns.iter()
                    .map(String::as_str)
                    .eq(yog_script_ids::system::THREADING)
            });
    let library_cancellation_source = library_cancellation_token
        && own
            .get(yog_script_ids::system::CANCELLATION_TOKEN_SOURCE, 0)
            .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::CANCELLATION_TOKEN_SOURCE)
            .is_some_and(|ns| {
                ns.iter()
                    .map(String::as_str)
                    .eq(yog_script_ids::system::THREADING)
            });
    let library_channels = [
        yog_script_ids::system::CHANNEL_READER,
        yog_script_ids::system::CHANNEL_WRITER,
    ]
    .into_iter()
    .all(|name| {
        own.get(name, 1).is_some_and(|ty| ty.library)
            && own.namespaces.get(name).is_some_and(|ns| {
                ns.iter()
                    .map(String::as_str)
                    .eq(yog_script_ids::system::THREADING_CHANNELS)
            })
    });
    let library_channel_iteration = library_channels
        && [
            yog_script_ids::system::ASYNC_ENUMERABLE,
            yog_script_ids::system::ASYNC_ENUMERATOR,
        ]
        .into_iter()
        .all(|name| {
            own.get(name, 1).is_some_and(|ty| ty.library)
                && own.namespaces.get(name).is_some_and(|ns| {
                    ns.iter()
                        .map(String::as_str)
                        .eq(yog_script_ids::system::COLLECTIONS_GENERIC)
                })
        });
    let library_channel_factory = library_channels
        && [
            (yog_script_ids::system::CHANNEL, 0),
            (yog_script_ids::system::CHANNEL, 1),
            (yog_script_ids::system::BOUNDED_CHANNEL_FULL_MODE, 0),
        ]
        .into_iter()
        .all(|(name, arity)| {
            own.get(name, arity).is_some_and(|ty| ty.library)
                && own.namespaces.get(name).is_some_and(|ns| {
                    ns.iter()
                        .map(String::as_str)
                        .eq(yog_script_ids::system::THREADING_CHANNELS)
                })
        });
    let library_result = own
        .get(yog_script_ids::system::RESULT, 2)
        .is_some_and(|ty| ty.library)
        && own
            .namespaces
            .get(yog_script_ids::system::RESULT)
            .is_some_and(|ns| ns == &[yog_script_ids::system::ROOT]);
    let library_native_statics = yog_script_ids::system::NATIVE_STATICS.map(|(name, namespace)| {
        (own.get(name, 0).is_some_and(|ty| ty.library)
            && own
                .namespaces
                .get(name)
                .is_some_and(|ns| ns.iter().map(String::as_str).eq(namespace.iter().copied())))
        .then_some(name)
    });
    let library_native_loans = yog_script_ids::system::NATIVE_LOANS.map(|(name, namespace, _)| {
        (own.get(name, 0)
            .is_some_and(|ty| ty.library && ty.interface)
            && own
                .namespaces
                .get(name)
                .is_some_and(|ns| ns.iter().map(String::as_str).eq(namespace.iter().copied())))
        .then_some(name)
    });
    let library_delegates = own
        .all()
        .filter(|(key, ty)| {
            ty.library
                && ty.delegate.is_some()
                && matches!(
                    key.name.as_str(),
                    yog_script_ids::system::ACTION | yog_script_ids::system::FUNC
                )
                && own
                    .namespaces
                    .get(&key.name)
                    .is_some_and(|ns| ns == &[yog_script_ids::system::ROOT])
        })
        .map(|(key, _)| (key.name.clone(), key.arity))
        .collect();
    let mut c = Checker {
        report,
        lookup: index.map(ClassIndex::lookup),
        own,
        scopes: vec![HashMap::new()],
        this: None,
        access_owner: None,
        side: Side::Shared,
        returns: None,
        yields: None,
        switched: Vec::new(),
        state_owner: false,
        inferred: None,
        directives: Arc::new(names::Directives::collect(&file.decls)),
        alias_stack: Vec::new(),
        ns: Vec::new(),
        nanites: allowed.nanites,
        to_server: allowed.to_server,
        content: allowed.content,
        type_params: Vec::new(),
        readonly_this: false,
        constructing: false,
        in_content: false,
        types: {
            let mut types = Types::with_semantics(written_types.is_some());
            types.collections = collections;
            types.library_tasks = library_tasks;
            types.library_semaphore = library_semaphore;
            types.library_signal = library_signal;
            types.library_countdown = library_countdown;
            types.library_di_scope = library_di_scope;
            types.library_di_builder = library_di_builder;
            types.library_registry = library_registry;
            types.library_completion_sources = library_completion_sources;
            types.library_error = library_error;
            types.library_time_span = library_time_span;
            types.library_cancellation_token = library_cancellation_token;
            types.library_cancellation_source = library_cancellation_source;
            types.library_native_statics = library_native_statics;
            types.library_native_loans = library_native_loans;
            types.library_result = library_result;
            types.library_delegates = library_delegates;
            types.library_channels = library_channels;
            types.library_channel_iteration = library_channel_iteration;
            types.library_channel_factory = library_channel_factory;
            types
        },
        written_types,
        bases: lineage::Bases::new(),
        delegates: delegates::Delegates::new(),
        operators: operators::Operators::new(),
        lambdas: Vec::new(),
        local_function_floors: Vec::new(),
        unsafe_code: 0,
        constraints: Vec::new(),
        meeting: false,
        non_null: Vec::new(),
        local_fns: Vec::new(),
        indexing: false,
        member_probe,
        signature_probe: signature.as_ref().map(|probe| crate::signature::Probe {
            site: probe.site,
            result: None,
        }),
    };
    if recover_attributes {
        c.attribute_headers(&file.decls);
        return (c.types, None);
    }
    c.type_bases();
    c.type_delegates();
    c.type_operators();
    c.types.method_implementation_marks = implementation.and_then(|(_, query)| {
        matches!(query, crate::Navigation::Implementations(_)).then(Vec::new)
    });
    c.decls(&file.decls);
    if signature.is_none() && c.member_probe.is_none() {
        c.check_interface_bindings(&file.decls, others);
    }
    if let Some((source, query)) = implementation {
        match query {
            crate::Navigation::Implementations(offset) => {
                c.types.implementations = c
                    .method_implementations(source, offset, &file.decls, others)
                    .unwrap_or_else(|| c.type_implementations(source, offset));
            }
            crate::Navigation::MethodFamily(offset) => {
                c.types.method_family = c.method_family(source, offset, &file.decls, others);
            }
            crate::Navigation::Hierarchy(offset) => {
                // Sibling aliases aren't retained in declaration context yet.
                let aliases = std::iter::once(file.decls.as_slice())
                    .chain(others.iter().copied())
                    .any(|decls| !names::Directives::collect(decls).aliases.is_empty());
                if !aliases {
                    c.types.hierarchy = c.type_hierarchy(source, offset);
                }
            }
        }
    }
    if let Some(probe) = signature {
        probe.result = c.signature_probe.take().and_then(|found| found.result);
    } else if c.member_probe.is_none() {
        inherit::check((&crate::system::DECLS, others), &file.decls, c.report);
    }
    if let Some(probe) = object_probe {
        probe.finish(&mut c, &file.decls, others);
    }
    (c.types, c.member_probe.and_then(|probe| probe.result))
}

impl Checker<'_, '_, '_> {
    /// Runs `f` in a scope of its own.
    fn scoped<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.scopes.push(HashMap::new());
        let out = f(self);
        self.scopes.pop();
        self.scopes_left(self.scopes.len());
        let depth = self.scopes.len();
        self.local_fns.retain(|(d, _)| *d <= depth);
        out
    }

    fn bind(&mut self, name: &str, t: Type) {
        self.bind_as(name, t, false);
    }

    /// `name` bound to a `t`; `fixed`: what it holds is read-only here (a
    /// `let`, an `in` parameter, a `foreach` item, a pattern's name).
    fn bind_as(&mut self, name: &str, ty: Type, fixed: bool) {
        self.bind_slot(name, ty, fixed, None);
    }

    fn bind_named(&mut self, name: &crate::ast::Name, ty: Type, fixed: bool) {
        self.bind_slot(&name.text, ty, fixed, Some(Types::binding_id(name)));
    }

    /// Ordinary source locals and explicit lambda parameters may shadow
    /// another binding, even though Java's lexical rules disallow it.
    fn bind_lexical(&mut self, name: &crate::ast::Name, ty: Type, fixed: bool) {
        if self
            .slot(&name.text)
            .is_some_and(|slot| slot.binding != Some(Types::binding_id(name)))
        {
            self.types.mark_shadowed_local(name);
        }
        self.bind_named(name, ty, fixed);
    }

    fn bind_slot(&mut self, name: &str, ty: Type, fixed: bool, binding: Option<usize>) {
        // A new local of the name: nothing proven of an older one holds.
        self.non_null.retain(|(_, n)| n != name);
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name.to_string(), Slot { ty, fixed, binding });
        }
    }

    fn local(&self, name: &str) -> Option<&Type> {
        self.slot(name).map(|s| &s.ty)
    }

    fn slot(&self, name: &str) -> Option<&Slot> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    /// Whether a `got` goes where `wanted` is: as it is, or through an
    /// implicit conversion one of them declares.
    fn converts(&self, got: &Type, wanted: &Type) -> bool {
        self.converts_plainly(got, wanted) || self.implicit(got, wanted).is_some()
    }

    /// Whether a `got` goes where `wanted` is as it is: a built-in
    /// conversion, or an own type that is the one wanted (inherits or
    /// implements it).
    fn converts_plainly(&self, got: &Type, wanted: &Type) -> bool {
        if got.converts_to(wanted) {
            return true;
        }
        if got.is_nullable() && !wanted.is_nullable() {
            return false;
        }
        match (got.non_null(), wanted.non_null()) {
            // An own type, or one it inherits, given the arguments wanted.
            (Type::Own(a, xs), Type::Own(b, ys)) => self.own_converts(a, xs, (b, ys), true),
            (Type::Array(..), wanted) => self.array_converts(got.non_null(), wanted),
            // An `ItemId` is a `ContentId<T>` (generic code's), a tag a `TagId<T>` too.
            (got @ (Type::Content(_) | Type::Tag(_)), wanted) => {
                content_ids::id_converts(got, wanted)
            }
            (Type::Tuple(got, _), Type::Tuple(wanted, _)) => self.tuple_converts(got, wanted),
            // A lambda or a method where a delegate of its shape is wanted.
            (Type::Fn(..), Type::Own(..)) => {
                match (self.delegate_sig(got), self.delegate_sig(wanted)) {
                    (Some((gp, gr)), Some((wp, wr))) => {
                        gp.len() == wp.len()
                            && wp.iter().zip(&gp).all(|(w, g)| self.converts(w, g))
                            && self.converts(&gr, &wr)
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// `base`: `this` as the class it inherits.
    fn base(&self) -> Type {
        match &self.this {
            Some(Type::Own(name, _)) => self
                .own
                .base_class(name)
                .map_or(Type::Unknown, |b| Type::own(b.to_string())),
            _ => Type::Unknown,
        }
    }

    /// Runs `f` with the code's `this`, side and expected result set.
    fn within<R>(
        &mut self,
        this: Option<Type>,
        side: Side,
        returns: Option<Type>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let saved = (
            std::mem::replace(&mut self.this, this),
            self.side,
            std::mem::replace(&mut self.returns, returns),
        );
        self.side = side;
        let out = self.scoped(f);
        (self.this, self.side, self.returns) = saved;
        out
    }
}
