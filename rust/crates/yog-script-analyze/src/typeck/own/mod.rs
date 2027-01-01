//! The types a source declares (and the library), as the checker looks
//! members up in them: fields and properties by type, methods by
//! signature, indexers, the components an object has, an enum's cases.
//! A type is its name and its arity, as C#'s: `List` and `List<T>`,
//! `Action<T>` and `Action<T1, T2>` are types apart (the CLR's `List`1`).

mod collect;
mod members;
mod templates;
mod threads;

use std::collections::HashMap;
use std::sync::Arc;

use crate::semantic::SymbolSource;

use crate::ast::{self, Method};

/// A declared type's identity: its name and how many type parameters it takes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct TypeKey {
    pub name: String,
    pub arity: usize,
}

impl TypeKey {
    pub fn new(name: impl Into<String>, arity: usize) -> Self {
        TypeKey {
            name: name.into(),
            arity,
        }
    }

    /// The type a written type names (`IList<T>` is `IList` of one): its
    /// last name and how many arguments it's given.
    pub fn of_written(t: &ast::Type) -> Option<Self> {
        match &t.kind {
            ast::TypeKind::Path { path, args } => {
                Some(TypeKey::new(path.last()?.text.clone(), args.len()))
            }
            _ => None,
        }
    }
}

impl OwnType {
    pub(super) fn method_origin(&self, name: &str, index: usize) -> Option<SymbolSource> {
        self.method_origins.get(name)?.get(index).copied().flatten()
    }

    /// Never changed, so shared rather than owned: a record, a `readonly
    /// class` (`Type`, an expression tree) — `Copy`, as `string` is.
    pub fn shared(&self) -> bool {
        self.record || (self.heap && self.readonly_all)
    }
}

/// A declared type's members, still as written (typed when looked up).
#[derive(Default)]
pub(crate) struct OwnType {
    pub(super) library: bool,
    // A unique source declaration. Merged/repeated declarations have no single destination.
    declaration: Option<(ast::Name, SymbolSource, Vec<String>)>,
    pub(super) documentation: Option<String>,
    pub(super) case_definitions: Option<HashMap<String, ast::Name>>,
    pub(super) value_definitions:
        HashMap<String, Option<(ast::Name, SymbolSource, crate::SemanticKind)>>,

    /// Public non-generic types declared directly in this type's body.
    pub nested_public: Vec<String>,
    /// The current flat type index cannot distinguish two same-name nested
    /// types. Never resolve a qualified nested access to a merged declaration.
    pub declaration_count: usize,
    pub values: HashMap<String, ast::Type>,
    pub events: std::collections::HashSet<String>,
    /// Fields explicitly declared private, resolved against their declaring type.
    pub private_fields: std::collections::HashSet<String>,
    pub readonly_fields: std::collections::HashSet<String>,
    pub private_setters: std::collections::HashSet<String>,
    pub setters: std::collections::HashSet<String>,
    pub methods: HashMap<String, Vec<Method>>,
    method_origins: HashMap<String, Vec<Option<SymbolSource>>>,
    /// The components an object of it has (`has Charge(…)`), by name.
    pub components: Vec<String>,
    pub completion: Option<Vec<super::completion::DeclaredMember>>,
    pub cases: Vec<String>,
    /// What it inherits and implements, as written (`: Machine, IList<T>`).
    pub bases: Vec<ast::Type>,
    /// An `interface`: what classes implement, never one's base class.
    pub interface: bool,
    /// An `abstract class`: inherited, never made.
    pub is_abstract: bool,
    /// Its objects live on the heap (a class, a `record`, an interface):
    /// never `Copy`.
    pub heap: bool,
    /// Its `readonly` methods (Rust's `&self`): the others change it.
    pub readonly: Vec<String>,
    /// A `readonly struct`, a `readonly class` or a record: every member is.
    pub readonly_all: bool,
    /// A record: set once, never changed; shared, so `Copy`.
    pub record: bool,
    /// Content of this kind (`block`): it inherits the kind's object.
    pub content: Option<String>,
    /// Its primary constructor's parameters (`class Obsolete(string message)`).
    pub ctor: Vec<ast::Param>,
    /// Its constructors written in its body, by their parameters.
    pub ctors: Vec<Vec<ast::Param>>,
    /// Its type parameters' names (`T` of `Box<T>`).
    pub generics: Vec<String>,
    /// How each may vary (`out T` of `IEnumerable<out T>`), in order.
    pub variance: Vec<Option<ast::Variance>>,
    /// An enum: an `Enum`, each case of its number (`Wood = 1`), a case's
    /// data its own (`Charging(i32 Rate)`); its values' numbers combined
    /// (`A | B`) and cast (`(i32)a`, `(Tier)5`) — a value made of a number
    /// carries no data.
    pub is_enum: bool,
    /// An enum's cases that carry data, their fields by case.
    pub variants: HashMap<String, Vec<ast::Param>>,
    /// Its indexers (`this[i32 i]`), still as written.
    pub indexers: Vec<Indexer>,
    /// A delegate: its signature, as written (what `Invoke` takes and gives).
    pub delegate: Option<Method>,
    /// The operators and conversions it declares.
    pub operators: Vec<ast::Operator>,
    /// How it crosses threads where its fields don't say: its
    /// `[Threads(ThreadSafety.…)]`'s case.
    pub threads: Option<String>,
    /// Its stored fields (fields and auto-properties, not static): what
    /// says whether it may cross threads.
    pub stored: Vec<String>,
    /// Declared private mutable instance fields, never computed properties.
    pub(super) exchangeable_fields: std::collections::HashSet<String>,
    /// Its static fields, and those of them each thread has its own of
    /// (`[ThreadStatic]`).
    pub statics: Vec<String>,
    pub thread_statics: Vec<String>,
    /// Its static methods' names.
    pub static_methods: Vec<String>,
    /// How what its methods' parameters take crosses threads
    /// (`[Crosses("work", Crossing.Moved)]`), by name and overload as
    /// `methods`: each parameter's name and crossing.
    pub crossings: HashMap<String, Vec<Vec<(String, String)>>>,
    /// Its type parameters' `where` constraints.
    pub wheres: Vec<ast::Where>,
    /// Each method's message template parameter (`[StructuredMessageTemplate]`),
    /// by name and overload as `methods`.
    pub templates: HashMap<String, Vec<Option<String>>>,
    /// Its body's constructors' crossings, as `ctors`.
    pub ctor_crossings: Vec<Vec<(String, String)>>,
    /// Its `required` fields and properties, by name.
    pub required: Vec<String>,
    /// Its `synced` fields and properties, by name: the server's to change.
    pub synced: Vec<String>,
    /// Whether each of its constructors (as `ctors`) is `[SetsRequiredMembers]`.
    pub ctor_sets_required: Vec<bool>,
}

/// An indexer as written: its getter (`get_Item`, what `x[i]` is typed as
/// a call of), and whether it's set too (`x[i] = v`).
#[derive(Clone)]
pub(crate) struct Indexer {
    pub get: Method,
    pub settable: bool,
}

/// A resolved extension candidate tracks whether its declaration belongs to
/// the bundled library, independently of optional editor metadata.
pub(super) struct ExtensionMethod {
    pub key: TypeKey,
    pub method: Method,
    pub origin: Option<SymbolSource>,
    pub library: bool,
}

/// Every type the source declares, by name and arity; the units it declares.
#[derive(Default)]
pub(crate) struct OwnTypes {
    types: HashMap<TypeKey, OwnType>,
    pub private_setter_names: std::collections::HashSet<String>,
    pub units: Vec<String>,
    /// The file's own methods (outside types), by name.
    pub methods: HashMap<String, Vec<Method>>,
    /// The side each of the file's methods runs on, by name (a `client` or
    /// a `server` one; none: shared).
    pub sides: HashMap<String, crate::index::Side>,
    pub values: HashMap<String, ast::Type>,
    /// What `extend` adds to the game's types, by their names.
    pub extended: HashMap<String, OwnType>,
    /// Extension methods (`static R F(this T x, …)`), by name: each with
    /// the type declaring it.
    pub(super) extension_methods: HashMap<String, Vec<ExtensionMethod>>,
    /// Each type's namespace (`namespace A.B;`), by its name.
    pub namespaces: HashMap<String, Vec<String>>,
    /// Exact declaration-file directives, shared across types in that file.
    pub(super) directives: HashMap<TypeKey, Arc<super::names::Directives>>,
    /// Namespace and directives of the file currently being collected.
    current: Vec<String>,
    current_nesting: Option<TypeKey>,
    /// Lexical scopes from the checked source, independent of the library
    /// declarations also loaded into the lookup index. None means ambiguous.
    current_lexical_roots: HashMap<TypeKey, Option<TypeKey>>,
    collecting_current: bool,
    current_directives: Arc<super::names::Directives>,
    /// Collecting another source of the project: its types only.
    types_only: bool,
    foreign_file_prefixes: Option<HashMap<String, usize>>,
    current_origin: Option<SymbolSource>,
    collecting_library: bool,
    collect_completion: bool,
    collect_documentation: bool,
}

impl OwnTypes {
    /// A nested type and its enclosing type share access to explicit private
    /// fields. Never grant that access through a merged/ambiguous flat key.
    pub(super) fn same_private_scope(&self, left: &TypeKey, right: &TypeKey) -> bool {
        if left == right {
            return true;
        }
        let root = |key| self.current_lexical_roots.get(key)?.as_ref();
        match (root(left), root(right)) {
            (Some(a), Some(b)) if a == b => root(a) == Some(a),
            _ => false,
        }
    }

    pub(super) fn file_method_origin(&self, name: &str, index: usize) -> Option<SymbolSource> {
        let prefixes = self.foreign_file_prefixes.as_ref()?;
        (index >= prefixes.get(name).copied().unwrap_or_default()).then_some(SymbolSource::Current)
    }

    pub(super) fn declaration(
        &self,
        name: &str,
        arity: usize,
    ) -> Option<(&ast::Name, SymbolSource)> {
        let own = self.get(name, arity)?;
        let (declaration, origin, namespace) = own.declaration.as_ref()?;
        // The current type model keys names/arity, not namespace; never navigate
        // to an unrelated namespace if its collection entry was overwritten.
        (self.namespaces.get(name)? == namespace).then_some((declaration, *origin))
    }

    /// The type `name` of `arity` type parameters.
    pub fn get(&self, name: &str, arity: usize) -> Option<&OwnType> {
        self.types.get(&TypeKey::new(name, arity))
    }

    /// The type `key` names.
    pub fn of_key(&self, key: &TypeKey) -> Option<&OwnType> {
        self.types.get(key)
    }

    /// A type named without its arguments (`Math`, a component, `this`'s):
    /// the one that takes none, else the one there is.
    pub fn named(&self, name: &str) -> Option<(&TypeKey, &OwnType)> {
        self.types
            .iter()
            .filter(|(k, _)| k.name == name)
            .min_by_key(|(k, _)| k.arity)
    }

    /// Whether a type is named `name`, of any arity.
    pub fn has(&self, name: &str) -> bool {
        self.named(name).is_some()
    }

    /// Every type, by key.
    pub fn all(&self) -> impl Iterator<Item = (&TypeKey, &OwnType)> {
        self.types.iter()
    }

    /// `key` and every type it inherits or implements, nearest first, each
    /// once (a cycle doesn't loop) — by key; their type arguments are the
    /// checker's (`Checker::lineage_of`).
    pub fn lineage(&self, key: &TypeKey) -> Vec<TypeKey> {
        let mut out = vec![key.clone()];
        let mut i = 0;
        while let Some(at) = out.get(i) {
            let bases: Vec<TypeKey> = self
                .types
                .get(at)
                .map(|t| t.bases.iter().filter_map(TypeKey::of_written).collect())
                .unwrap_or_default();
            for b in bases {
                if !out.contains(&b) {
                    out.push(b);
                }
            }
            i += 1;
        }
        for base in self.implicit_bases(key) {
            if !out.contains(&base) {
                out.push(base);
            }
        }
        out
    }

    /// What type `key` inherits unwritten, as C#'s: an enum's `Enum`, a
    /// content's its kind's object (`BlockObject`), then `object`, every
    /// type's base — those the library declares.
    pub fn implicit_bases(&self, key: &TypeKey) -> Vec<TypeKey> {
        let own = self.types.get(key);
        let is_enum = own.is_some_and(|t| t.is_enum);
        let enum_base = is_enum.then(|| TypeKey::new(yog_script_ids::system::ENUM, 0));
        let content_base = own
            .and_then(|t| t.content.as_deref())
            .and_then(crate::content_base)
            .map(|b| TypeKey::new(b, 0));
        let object = TypeKey::new(yog_script_ids::clr::OBJECT, 0);
        enum_base
            .into_iter()
            .chain(content_base)
            .chain([object])
            .filter(|k| k != key && self.types.contains_key(k))
            .collect()
    }

    /// The lineage of the type named `name` (written without arguments).
    pub fn lineage_named(&self, name: &str) -> Vec<TypeKey> {
        self.named(name)
            .map(|(k, _)| self.lineage(k))
            .unwrap_or_default()
    }

    /// Whether the type named `a` is `b`, inherits it or implements it.
    pub fn is_a(&self, a: &str, b: &str) -> bool {
        self.lineage_named(a).iter().any(|t| t.name == b)
    }

    /// The class the type named `name` inherits (not an interface it implements).
    pub fn base_class(&self, name: &str) -> Option<&str> {
        let (_, t) = self.named(name)?;
        t.bases
            .iter()
            .filter_map(TypeKey::of_written)
            .find(|b| self.types.get(b).is_some_and(|o| !o.interface))
            .and_then(|b| self.types.get_key_value(&b))
            .map(|(k, _)| k.name.as_str())
    }
}
