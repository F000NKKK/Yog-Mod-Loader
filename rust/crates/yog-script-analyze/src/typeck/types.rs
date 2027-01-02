//! Each expression's type, as the checker found it: what a compiler needs
//! to write the code (a local's declaration, a value boxed, a switch's
//! result) and an editor to show.

use std::{collections::HashMap, num::NonZeroUsize};

use super::model::Type;
use crate::ast::{Expr, Pass};

/// The types of a checked file's expressions. An expression is known by
/// its node in the file's tree — which, once checked, isn't changed — so
/// two that share a place (a macro's output, all at its call) stay apart.
#[derive(Debug, Default)]
pub struct Types {
    pub(crate) collections: crate::CollectionKinds,
    pub(super) library_tasks: bool,
    pub(super) library_semaphore: bool,
    pub(super) library_signal: bool,
    pub(super) library_countdown: bool,
    pub(super) library_di_scope: bool,
    pub(super) library_di_builder: bool,
    pub(super) library_registry: bool,
    pub(super) library_completion_sources: bool,
    pub(super) library_error: bool,
    pub(super) library_time_span: bool,
    pub(super) library_cancellation_token: bool,
    pub(super) library_cancellation_source: bool,
    pub(super) library_native_statics:
        [Option<&'static str>; yog_script_ids::system::NATIVE_STATICS.len()],
    pub(super) library_native_loans:
        [Option<&'static str>; yog_script_ids::system::NATIVE_LOANS.len()],
    pub(super) library_result: bool,
    pub(super) library_delegates: Vec<(String, usize)>,
    pub(super) library_channels: bool,
    pub(super) library_channel_factory: bool,
    pub(super) library_channel_iteration: bool,
    types: HashMap<usize, Type>,
    /// Checked SDK payload names for written types.
    written_yog: HashMap<usize, String>,
    /// Checked bundled native value declarations.
    written_native: HashMap<usize, String>,
    /// Checked nominal interface names, independent of how the source spells them.
    written_interfaces: HashMap<usize, (String, Vec<Type>)>,
    /// Only requested by an editor, never allocated during normal builds.
    semantic: Option<crate::semantic::Marks>,
    inferred_bindings: Option<Vec<(crate::token::Span, String, Type)>>,
    pub(super) parameter_hints: Option<Vec<(crate::token::Span, String)>>,
    symbol_definitions: Option<crate::semantic::SymbolDefinitions>,
    pub(super) applicable_calls: Option<crate::semantic::SymbolDefinitions>,
    type_definitions: Option<Vec<crate::semantic::TypeDefinitionMark>>,
    pub(crate) implementations: Vec<crate::semantic::TypeDefinition>,
    pub(crate) hierarchy: Option<crate::semantic::TypeHierarchy>,
    pub(crate) method_family: Option<Vec<crate::semantic::TypeDefinition>>,
    pub(super) method_implementation_marks: Option<Vec<super::method_implementations::MethodMark>>,
    attribute_details: Option<Vec<AttributeDetails>>,
    /// The operators a type declares that expressions are (`a + b`, `-a`,
    /// `(Energy)n`), by expression.
    operators: HashMap<usize, OperatorUse>,
    /// The implicit conversions values go through where they're handed
    /// on, by expression.
    conversions: HashMap<usize, OperatorUse>,
    /// The types values are recast to where they go by variance only (the
    /// JVM's generics have none), by expression.
    recasts: HashMap<usize, Type>,
    /// The lambdas given where an expression tree is wanted
    /// (`Expression<Func<i32, bool>>`), by the lambda.
    quoted: HashMap<usize, Quoted>,
    /// What each `foreach`'s items are, by what it goes through.
    items: HashMap<usize, Type>,
    /// The type of each name a pattern binds (`let r`, `Monster m`), by the name.
    bindings: HashMap<usize, Type>,
    /// The constructor each `new T(…)` chose: which of the type's, its body's
    /// in order and then its primary one, by the `new`.
    constructors: HashMap<usize, usize>,
    /// A `new` whose constructor's `params` takes its arguments from one on
    /// (the call's expanded form): from where, and the array's item type.
    constructor_rests: HashMap<usize, (usize, Type)>,
    /// Exact interface method slots selected by the checker, by (type, arity, declaration index).
    pub(super) interface_methods: HashMap<(String, usize, usize), InterfaceMethodSlot>,
    /// Resolved interface instances introduced by each authored type (open for generic owners).
    pub(super) interface_instances: HashMap<(String, usize), Vec<Type>>,
    /// The method each call chose, by the call.
    methods: HashMap<usize, MethodUse>,
    /// Explicit readonly interface loans, keyed by their local owner binding.
    interface_loans: Vec<InterfaceLoan>,
    /// Checked ownership exchanges, not arbitrary calls named Replace.
    pub(super) ownership_exchanges: std::collections::HashSet<usize>,
    /// Moved exchanges require a visit by the flow-sensitive borrow checker.
    pub(super) moved_exchange_sites: HashMap<usize, crate::token::Span>,
    /// Exact list local declarations reached by nested callable bodies.
    pub(super) captured_list_locals: std::collections::HashSet<usize>,
    /// The getter selected for an authored or bundled index expression.
    indexers: HashMap<usize, MethodUse>,
    /// Calls across sides, by the call.
    messages: HashMap<usize, Message>,
    /// The operators `op=` applies (`v += w` on a `Vec`), by the place it
    /// writes.
    assigned: HashMap<usize, OperatorUse>,
    /// The names that are a local's or a parameter's (not a member's), by
    /// the name's expression.
    locals: HashMap<usize, Option<NonZeroUsize>>,
    /// Only declarations that shadow an enclosing local need a Java alias.
    shadowed_locals: HashMap<usize, usize>,
    /// The bound a type parameter's value is reached through, by the
    /// value (`t.Score()` of `where T : IScore`: `IScore`).
    bounded: HashMap<usize, Type>,
    /// The locals each lambda handed to another thread takes from its
    /// owner (not `Copy`): moved there, by the lambda.
    moved_away: HashMap<usize, Vec<String>>,
    /// The strings written for message templates, by the string.
    templates: HashMap<usize, super::templates::MessageTemplate>,
    /// What each lambda captures, by the lambda (`threads/captures.rs`).
    captures: HashMap<usize, Vec<super::threads::Capture>>,
}

/// A lambda given as an expression tree: its delegate's type, and the
/// parameters and result the delegate gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Quoted {
    pub delegate: Type,
    pub params: Vec<Type>,
    pub ret: Type,
}

/// An operator or a conversion a type declares, as used: the type, its
/// method (`op_Addition`, `op_Implicit`).
#[derive(Debug, Clone, PartialEq)]
pub struct OperatorUse {
    pub owner: Type,
    pub method: String,
}

/// A method as a call chose it: its type (none: the file's), its name,
/// which of the type's methods of that name (in declaration order), its
/// parameters and result as declared (its type parameters unbound).
/// A call across sides: the file's method it runs on the other side, and
/// which way it goes.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub method: String,
    /// From a client to the server (else from the server to a client).
    pub to_server: bool,
}

/// A distinct checked interface method slot. Owner and argument types use
/// namespace-qualified nominal identities, including closed generic arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct InterfaceMethodSlot {
    pub declaring_interface: Type,
    pub method: String,
    pub generics: usize,
    pub parameters: Vec<Type>,
    pub passes: Vec<Option<crate::ast::Pass>>,
    pub result: Type,
    /// The declaration's position, not the implementing method's position.
    pub declaration_index: usize,
    pub library: bool,
}

impl InterfaceMethodSlot {
    /// Close an authored interface's template with the selected receiver's type arguments.
    /// Generic methods require a separate method-argument binding.
    pub fn specialize_owner(&self, arguments: &[Type]) -> Option<Self> {
        let Type::Own(_, parameters) = &self.declaring_interface else {
            return None;
        };
        if self.generics != 0 || parameters.len() != arguments.len() {
            return None;
        }
        let bound = parameters
            .iter()
            .zip(arguments)
            .map(|(param, argument)| {
                let Type::Param(name) = param else {
                    return None;
                };
                Some((name.clone(), argument.clone()))
            })
            .collect::<Option<HashMap<_, _>>>()?;
        let mut closed = self.clone();
        closed.declaring_interface = self.declaring_interface.substitute(&bound);
        closed.parameters = self
            .parameters
            .iter()
            .map(|ty| ty.substitute(&bound))
            .collect();
        closed.result = self.result.substitute(&bound);
        Some(closed)
    }

    /// Backend-neutral encoded identity of this exact checked declaring slot.
    /// No source-order ordinal participates in the symbol.
    pub fn symbol_suffix(&self) -> String {
        use std::fmt::Write;
        let canonical = format!(
            "{:?}::{}<{}>({:?},{:?}):{:?}",
            self.declaring_interface,
            self.method,
            self.generics,
            self.parameters,
            self.passes,
            self.result
        );
        let mut suffix = String::new();
        for byte in canonical.bytes() {
            write!(&mut suffix, "{byte:02x}").expect("writing to String cannot fail");
        }
        suffix
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MethodUse {
    pub owner: Option<String>,
    /// Its type's arity (`ValueTuple<T1, T2>`'s 2): one of its name.
    pub owner_arity: usize,
    /// Type arguments of the actual declaring owner, including inherited views.
    pub owner_arguments: Vec<Type>,
    pub name: String,
    pub overload: usize,
    pub params: Vec<Type>,
    /// Passing mode of each declared parameter, in the same canonical order.
    pub parameter_passes: Vec<Option<Pass>>,
    pub ret: Type,
    /// Its parameters as the call takes them (its type parameters bound).
    pub taken: Vec<Type>,
    /// Result selected at this call, after receiver and method type substitution.
    pub taken_result: Type,
    /// Its own type parameters' types in this call, in order.
    pub type_args: Vec<Type>,
    /// An extension method (`xs.Where(…)`): the receiver its first argument.
    pub extension: bool,
    /// A bundled System.Linq extension, not an authored method of the same name.
    pub library_linq_extension: bool,
    /// How many type parameters of its own it has (`F<A, B>`: 2).
    pub generics: usize,
    /// Its `params` parameter takes the arguments from this one on, packed
    /// in an array of its item type (the call's expanded form).
    pub rest_from: Option<usize>,
    /// Checked element type of an expanded params array, including empty calls.
    pub rest_item: Option<Type>,
}

/// A nominal readonly conversion at a resolved call site. The native
/// backend verifies the exact interface lineage and ownership boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct InterfaceLoan {
    pub(super) site: usize,
    pub binding: usize,
    pub actual: Type,
    pub contract: Type,
    pub callee: Type,
}

type AttributeDetails = (crate::token::Span, String, Option<String>, String);

impl Types {
    /// A declaration or its implementation's exact checked interface slot.
    pub fn interface_method(
        &self,
        owner: &str,
        arity: usize,
        index: usize,
    ) -> Option<&InterfaceMethodSlot> {
        self.interface_methods
            .get(&(owner.to_owned(), arity, index))
    }

    /// Resolved interface lineage, deduplicated by full nominal identity and arguments.
    pub fn interface_instances(&self, owner: &str, arity: usize) -> Option<&[Type]> {
        self.interface_instances
            .get(&(owner.to_owned(), arity))
            .map(Vec::as_slice)
    }

    /// Specialize the resolved lineage using the owner's actual type arguments.
    /// The canonical parameter names remain an analyzer detail.
    pub fn specialized_interface_instances(
        &self,
        owner: &str,
        arguments: &[Type],
    ) -> Option<Vec<Type>> {
        let bound = arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| (format!("$owner{index}"), argument.clone()))
            .collect();
        Some(
            self.interface_instances(owner, arguments.len())?
                .iter()
                .map(|instance| instance.substitute(&bound))
                .collect(),
        )
    }

    /// True only for the bundled DI scope and Shared<T> contract.
    pub fn library_di_scope(&self) -> bool {
        self.library_di_scope
    }

    /// True only for the bundled builder, lifetime and Shared<T> contract.
    pub fn library_di_builder(&self) -> bool {
        self.library_di_builder
    }

    /// True only for the bundled Yog registration authority.
    pub fn library_registry(&self) -> bool {
        self.library_registry
    }

    /// True only when both arities of the bundled Task contract are unshadowed.
    pub fn library_tasks(&self) -> bool {
        self.library_tasks
    }

    /// True only for the bundled System.Threading.Semaphore.
    pub fn library_semaphore(&self) -> bool {
        self.library_semaphore
    }

    /// True only for the bundled System.Threading.Signal.
    pub fn library_signal(&self) -> bool {
        self.library_signal
    }

    /// True only for the bundled System.Threading.Countdown.
    pub fn library_countdown(&self) -> bool {
        self.library_countdown
    }

    /// True only when both arities of the bundled completion source are unshadowed.
    pub fn library_completion_sources(&self) -> bool {
        self.library_completion_sources
    }

    /// True only for the unshadowed bundled System.Error.
    pub fn library_error(&self) -> bool {
        self.library_error
    }

    /// True only for the unshadowed bundled System.TimeSpan.
    pub fn library_time_span(&self) -> bool {
        self.library_time_span
    }

    /// True only for the unshadowed bundled System.Threading token.
    pub fn library_cancellation_token(&self) -> bool {
        self.library_cancellation_token
    }

    /// True only when the bundled token and its owning source are unshadowed.
    pub fn library_cancellation_source(&self) -> bool {
        self.library_cancellation_source
    }

    /// The bundled factory returns a fresh owned source, never an alias
    /// of either argument. Backends may use this for disposal/lowering.
    pub fn is_linked_cancellation_source(&self, value: &Expr) -> bool {
        use yog_script_ids::system::{CANCELLATION_TOKEN, CANCELLATION_TOKEN_SOURCE};
        self.library_cancellation_source()
            && self.of(value) == Some(&Type::own(CANCELLATION_TOKEN_SOURCE))
            && self.method(value).is_some_and(|method| {
                method.owner.as_deref() == Some(CANCELLATION_TOKEN_SOURCE)
                    && method.owner_arity == 0
                    && method.name == "Linked"
                    && !method.extension
                    && method.generics == 0
                    && method.rest_from.is_none()
                    && method.params
                        == [Type::own(CANCELLATION_TOKEN), Type::own(CANCELLATION_TOKEN)]
                    && method.ret == Type::own(CANCELLATION_TOKEN_SOURCE)
            })
    }

    /// True only for the unshadowed bundled channel endpoint declarations.
    pub fn library_channels(&self) -> bool {
        self.library_channels
    }

    /// True only when the bundled channel factory, root and full mode are unshadowed.
    pub fn library_channel_factory(&self) -> bool {
        self.library_channel_factory
    }

    /// True only for the bundled channel endpoints and both async iterator interfaces.
    pub fn library_channel_iteration(&self) -> bool {
        self.library_channel_iteration
    }

    /// True only for the unshadowed bundled System.Math contract.
    pub fn library_math(&self) -> bool {
        self.library_native_static(yog_script_ids::system::MATH)
    }

    /// A resolved bundled static contract eligible for native value lowering.
    pub fn library_native_static(&self, name: &str) -> bool {
        self.library_native_statics.contains(&Some(name))
    }

    /// True only for the unshadowed bundled native borrowed interface.
    pub fn library_native_loan(&self, name: &str) -> bool {
        self.library_native_loans.contains(&Some(name))
    }

    /// Ignore authored types and local variables that shadow SDK names.
    pub fn native_static_receiver(&self, expr: &Expr, name: &str) -> bool {
        self.library_native_static(name)
            && !self.is_local(expr)
            && matches!(self.of(expr), Some(Type::Static(owner, args)) if owner == name && args.is_empty())
    }

    /// True only for the unshadowed bundled System.Result contract.
    pub fn library_result(&self) -> bool {
        self.library_result
    }

    /// The resolved bundled Action/Func arity, not a same-named user type.
    pub fn library_delegate(&self, name: &str, arity: usize) -> bool {
        self.library_delegates
            .iter()
            .any(|(n, count)| n == name && *count == arity)
    }

    pub(super) fn with_semantics(enabled: bool) -> Self {
        Self {
            semantic: enabled.then(Vec::new),
            inferred_bindings: enabled.then(Vec::new),
            parameter_hints: enabled.then(Vec::new),
            symbol_definitions: enabled.then(Vec::new),
            applicable_calls: enabled.then(Vec::new),
            type_definitions: enabled.then(Vec::new),
            attribute_details: enabled.then(Vec::new),
            ..Self::default()
        }
    }

    pub(crate) fn attribute_details(&self) -> &[AttributeDetails] {
        self.attribute_details.as_deref().unwrap_or_default()
    }

    pub(super) fn mark_attribute_details(&mut self, detail: AttributeDetails) {
        if let Some(details) = &mut self.attribute_details {
            details.push(detail);
        }
    }

    pub(crate) fn inferred_bindings(&self) -> &[(crate::token::Span, String, Type)] {
        self.inferred_bindings.as_deref().unwrap_or_default()
    }

    pub(crate) fn parameter_hints(&self) -> &[(crate::token::Span, String)] {
        self.parameter_hints.as_deref().unwrap_or_default()
    }

    pub(super) fn mark_inferred_binding(&mut self, name: &crate::ast::Name, ty: &Type) {
        if let Some(bindings) = &mut self.inferred_bindings {
            bindings.push((name.span, name.text.clone(), ty.clone()));
        }
    }

    pub(crate) fn semantic_marks(&self) -> &[(crate::token::Span, crate::SemanticKind, String)] {
        self.semantic.as_deref().unwrap_or_default()
    }

    pub(super) fn mark(
        &mut self,
        span: crate::token::Span,
        kind: crate::SemanticKind,
        spelling: &str,
    ) {
        if let Some(marks) = &mut self.semantic {
            marks.push((span, kind, spelling.to_owned()));
        }
    }

    pub(crate) fn applicable_calls(&self) -> &[crate::semantic::SymbolDefinition] {
        self.applicable_calls.as_deref().unwrap_or_default()
    }
    pub(super) fn mark_applicable_call_definition(
        &mut self,
        span: crate::token::Span,
        method: &crate::ast::Name,
        origin: crate::semantic::SymbolSource,
    ) {
        if let Some(calls) = &mut self.applicable_calls {
            calls.push((
                span,
                method.span,
                method.text.clone(),
                origin,
                crate::SemanticKind::Method,
            ));
        }
    }

    pub(crate) fn symbol_definitions(&self) -> &[crate::semantic::SymbolDefinition] {
        self.symbol_definitions.as_deref().unwrap_or_default()
    }

    pub(super) fn mark_call_definition(
        &mut self,
        call: crate::token::Span,
        method: &crate::ast::Name,
        origin: crate::semantic::SymbolSource,
    ) {
        self.mark_symbol_definition(call, method, origin, crate::SemanticKind::Method);
    }

    pub(super) fn mark_symbol_definition(
        &mut self,
        at: crate::token::Span,
        name: &crate::ast::Name,
        origin: crate::semantic::SymbolSource,
        kind: crate::SemanticKind,
    ) {
        if let Some(definitions) = &mut self.symbol_definitions {
            definitions.push((at, name.span, name.text.clone(), origin, kind));
        }
    }

    pub(crate) fn type_definitions(&self) -> &[crate::semantic::TypeDefinitionMark] {
        self.type_definitions.as_deref().unwrap_or_default()
    }

    pub(super) fn mark_type_definition(&mut self, mark: crate::semantic::TypeDefinitionMark) {
        if let Some(definitions) = &mut self.type_definitions {
            definitions.push(mark);
        }
    }

    pub(crate) fn collects_semantics(&self) -> bool {
        self.semantic.is_some()
    }

    /// The type `e`'s value is recast to, going where it's wanted by
    /// variance (`IEnumerable<string>` as an `IEnumerable<object>`).
    /// Lambda `e` as an expression tree, when it's given as one.
    pub fn quoted(&self, e: &Expr) -> Option<&Quoted> {
        self.quoted.get(&key(e))
    }

    pub(super) fn set_quoted(&mut self, e: &Expr, quoted: Quoted) {
        self.quoted.insert(key(e), quoted);
    }

    pub fn recast(&self, e: &Expr) -> Option<&Type> {
        self.recasts.get(&key(e))
    }

    pub(super) fn set_recast(&mut self, e: &Expr, to: Type) {
        self.recasts.insert(key(e), to);
    }

    /// The method call `e` chose, when it's an own one.
    /// What `foreach` over `iter` gives each time.
    pub fn item(&self, iter: &Expr) -> Option<&Type> {
        self.items.get(&key(iter))
    }

    pub(super) fn set_item(&mut self, iter: &Expr, t: Type) {
        self.items.insert(key(iter), t);
    }

    /// The type of name `n` a pattern binds.
    pub fn binding(&self, n: &crate::ast::Name) -> Option<&Type> {
        self.bindings.get(&(std::ptr::from_ref(n) as usize))
    }

    pub(super) fn set_binding(&mut self, n: &crate::ast::Name, t: Type) {
        self.bindings.insert(std::ptr::from_ref(n) as usize, t);
    }

    /// Which of its type's constructors `new` expression `e` chose.
    pub fn constructor(&self, e: &Expr) -> Option<usize> {
        self.constructors.get(&key(e)).copied()
    }

    /// Where `new` expression `e`'s `params` arguments start, and their
    /// item type, when it packs them.
    pub fn constructor_rest(&self, e: &Expr) -> Option<&(usize, Type)> {
        self.constructor_rests.get(&key(e))
    }

    pub(super) fn set_constructor_rest(&mut self, e: &Expr, from: usize, item: Type) {
        self.constructor_rests.insert(key(e), (from, item));
    }

    pub(super) fn set_constructor(&mut self, e: &Expr, index: usize) {
        self.constructors.insert(key(e), index);
    }

    pub fn method(&self, e: &Expr) -> Option<&MethodUse> {
        self.methods.get(&key(e))
    }

    /// All resolved method uses in this checked unit. Consumers that need
    /// deterministic output must order the selected nominal contracts.
    pub fn method_uses(&self) -> impl Iterator<Item = &MethodUse> {
        self.methods.values()
    }

    /// The checked getter selected for an index expression (not an array).
    pub fn indexer(&self, e: &Expr) -> Option<&MethodUse> {
        self.indexers.get(&key(e))
    }

    pub(super) fn set_indexer(&mut self, e: &Expr, getter: MethodUse) {
        self.indexers.insert(key(e), getter);
    }

    /// Call `e` across sides, when it's one.
    pub fn message(&self, e: &Expr) -> Option<&Message> {
        self.messages.get(&key(e))
    }

    pub(super) fn set_message(&mut self, e: &Expr, m: Message) {
        self.messages.insert(key(e), m);
    }

    /// Whether name `e` is a local's or a parameter's (not a member's).
    pub fn is_local(&self, e: &Expr) -> bool {
        self.locals.contains_key(&key(e))
    }

    /// What lambda `e` captures: locals of the code around it, `this`,
    /// statics it reaches.
    pub(super) fn captures(&self, e: &Expr) -> &[super::threads::Capture] {
        self.captures.get(&key(e)).map_or(&[], Vec::as_slice)
    }

    /// The locals lambda `e` takes with it to another thread: moved away
    /// from the code around it.
    pub fn moved_away(&self, e: &Expr) -> &[String] {
        self.moved_away.get(&key(e)).map_or(&[], Vec::as_slice)
    }

    pub(super) fn set_moved_away(&mut self, e: &Expr, names: Vec<String>) {
        self.moved_away.insert(key(e), names);
    }

    /// Lambda `lambda` (by its key) captures `c` (once, by its name).
    pub(super) fn capture(&mut self, lambda: usize, c: super::threads::Capture) {
        let all = self.captures.entry(lambda).or_default();
        if !all.iter().any(|o| o.name == c.name) {
            all.push(c);
        }
    }

    /// The bound value `e` (of a type parameter) is reached through.
    pub fn bounded(&self, e: &Expr) -> Option<&Type> {
        self.bounded.get(&key(e))
    }

    pub(super) fn set_bounded(&mut self, e: &Expr, t: Type) {
        self.bounded.insert(key(e), t);
    }

    /// String `e` written for a message template, if it's one.
    pub fn template(&self, e: &Expr) -> Option<&super::templates::MessageTemplate> {
        self.templates.get(&key(e))
    }

    pub(super) fn set_template(&mut self, e: &Expr, t: super::templates::MessageTemplate) {
        self.set(e, Type::String);
        self.templates.insert(key(e), t);
    }

    pub(crate) fn key_of(e: &Expr) -> usize {
        key(e)
    }

    pub(super) fn set_local(&mut self, e: &Expr, binding: Option<usize>) {
        self.locals
            .insert(key(e), binding.and_then(NonZeroUsize::new));
    }

    /// The exact authored declaration a local read or write refers to.
    /// Synthetic slots, such as an implicit lambda item, have no Name node.
    pub fn local_binding(&self, e: &Expr) -> Option<usize> {
        self.locals
            .get(&key(e))
            .copied()
            .flatten()
            .map(NonZeroUsize::get)
    }

    /// Identity of a Name node in the checked tree (not its spelling or span).
    pub fn binding_id(n: &crate::ast::Name) -> usize {
        std::ptr::from_ref(n) as usize
    }

    pub(super) fn mark_shadowed_local(&mut self, n: &crate::ast::Name) {
        let next = self.shadowed_locals.len() + 1;
        self.shadowed_locals
            .entry(Self::binding_id(n))
            .or_insert(next);
    }

    /// Stable compiler-local alias number for a declaration that shadows another.
    pub fn local_alias(&self, binding: usize) -> Option<usize> {
        self.shadowed_locals.get(&binding).copied()
    }

    /// A bundled Memory.Replace call with checked ownership transfer.
    pub fn ownership_exchange(&self, e: &Expr) -> bool {
        self.ownership_exchanges.contains(&key(e))
    }

    /// Every moved exchange discovered by type checking, including those
    /// in a source construct the borrow checker does not yet traverse.
    pub(crate) fn moved_exchange_sites(
        &self,
    ) -> impl Iterator<Item = (usize, crate::token::Span)> + '_ {
        self.moved_exchange_sites
            .iter()
            .map(|(&key, &span)| (key, span))
    }

    /// Exact bundled List construction with fresh, empty storage.
    pub(crate) fn fresh_exchange_list(&self, e: &Expr) -> bool {
        self.of(e).is_some_and(|ty| {
            matches!(
                self.collections().checked(ty),
                Some((crate::CollectionKind::List, _))
            )
        }) && matches!(&e.kind, crate::ast::ExprKind::New {ty: Some(_), args, init, items}
                if args.as_deref().unwrap_or_default().is_empty() && init.is_empty() && items.is_empty())
    }

    /// A captured list local cannot transfer its storage while a closure
    /// or local function can still use it (including forward declarations).
    pub(crate) fn captured_list_local(&self, e: &Expr) -> bool {
        self.local_binding(e)
            .is_some_and(|binding| self.captured_list_locals.contains(&binding))
    }

    pub(super) fn set_method(&mut self, e: &Expr, used: MethodUse) {
        self.methods.insert(key(e), used);
    }

    pub(super) fn add_interface_loan(
        &mut self,
        expr: &Expr,
        binding: usize,
        actual: Type,
        contract: Type,
        callee: Type,
    ) {
        self.interface_loans.push(InterfaceLoan {
            site: key(expr),
            binding,
            actual,
            contract,
            callee,
        });
    }

    /// Each distinct explicit readonly loan retains the full resolved types.
    pub fn interface_loans(&self) -> &[InterfaceLoan] {
        &self.interface_loans
    }

    /// Retrieve the exact argument expression's checked loan, not another
    /// use of a local with a different interface contract.
    pub fn interface_loan_at(&self, expr: &Expr) -> Option<&InterfaceLoan> {
        self.interface_loans
            .iter()
            .find(|loan| loan.site == key(expr))
    }

    /// The catalog name of a checked written SDK payload, not a homonymous user type.
    pub fn written_yog(&self, t: &crate::ast::Type) -> Option<&str> {
        self.written_yog
            .get(&(std::ptr::from_ref(t) as usize))
            .map(String::as_str)
    }

    pub(super) fn set_written_yog(&mut self, t: &crate::ast::Type, name: &str) {
        self.written_yog
            .insert(std::ptr::from_ref(t) as usize, name.to_owned());
    }

    pub fn written_native(&self, t: &crate::ast::Type) -> Option<&str> {
        self.written_native
            .get(&(std::ptr::from_ref(t) as usize))
            .map(String::as_str)
    }

    pub(super) fn set_written_native(&mut self, t: &crate::ast::Type, name: &str) {
        self.written_native
            .insert(std::ptr::from_ref(t) as usize, name.to_owned());
    }

    pub fn written_interface(&self, t: &crate::ast::Type) -> Option<(&str, &[Type])> {
        self.written_interfaces
            .get(&(std::ptr::from_ref(t) as usize))
            .map(|(owner, args)| (owner.as_str(), args.as_slice()))
    }

    pub(super) fn set_written_interface(
        &mut self,
        t: &crate::ast::Type,
        owner: String,
        args: Vec<Type>,
    ) {
        self.written_interfaces
            .insert(std::ptr::from_ref(t) as usize, (owner, args));
    }

    /// `e`'s type, if it was checked.
    pub fn of(&self, e: &Expr) -> Option<&Type> {
        self.types.get(&key(e))
    }

    /// The declared operator `e` is, if it's one.
    pub fn operator(&self, e: &Expr) -> Option<&OperatorUse> {
        self.operators.get(&key(e))
    }

    /// The implicit conversion `e`'s value goes through, if any.
    pub fn conversion(&self, e: &Expr) -> Option<&OperatorUse> {
        self.conversions.get(&key(e))
    }

    /// The declared operator `place op= …` applies, if it's one.
    pub fn assigned(&self, place: &Expr) -> Option<&OperatorUse> {
        self.assigned.get(&key(place))
    }

    pub(super) fn set(&mut self, e: &Expr, t: Type) {
        self.types.insert(key(e), t);
    }

    pub(super) fn set_operator(&mut self, e: &Expr, used: OperatorUse) {
        self.operators.insert(key(e), used);
    }

    pub(super) fn set_assigned(&mut self, place: &Expr, used: OperatorUse) {
        self.assigned.insert(key(place), used);
    }

    pub(super) fn set_conversion(&mut self, e: &Expr, used: OperatorUse) {
        self.conversions.insert(key(e), used);
    }
}

/// A node's address: its identity in the tree.
fn key(e: &Expr) -> usize {
    std::ptr::from_ref(e) as usize
}
