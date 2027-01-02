//! The bus described: what each address carries, asked of the bus itself
//! (services the runtime provides) — discovery, checking, bindings.

use yog_data::Schema;

/// What an address is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Schema)]
pub enum AddressKind {
    /// Emitted; anyone listens.
    Event,
    /// Called; one provider answers.
    Service,
}

/// An address's descriptor.
#[derive(Debug, Clone, PartialEq, Schema)]
pub struct Descriptor {
    pub address: String,
    pub kind: AddressKind,
    pub doc: String,
    /// The payload's shape.
    pub shape: yog_data::ShapeDoc,
    /// A service's reply's shape.
    pub reply: Option<yog_data::ShapeDoc>,
    /// The interfaces it implements (`yog:energy/storage`): what [`Find`] finds it by.
    #[data(default)]
    pub interfaces: Vec<String>,
}

/// A declared import, inspected offline rather than discovered on the bus.
#[derive(Debug, Clone, PartialEq, Schema)]
pub struct ImportContract {
    /// The exact wire request and reply.
    pub descriptor: Descriptor,
    /// Wire parameter names in declaration order, excluding an injected Registry.
    /// One parameter crosses as itself; zero or several cross as a record.
    pub parameters: Vec<String>,
}

mod object_contract;
pub use object_contract::{
    ObjectInterface, ObjectInterfaceTemplate, ObjectMember, ObjectMemberKind,
    ObjectMethodDeclaration, ObjectPass, ObjectTypeParameter, ObjectVariance,
};

mod result_contract;
pub use result_contract::{ResultContractDescription, ResultContractProbe, ResultImportContract};

mod result_layout;
pub use result_layout::{
    ExactRustLayout, ImportRequestLayout, LayoutContext, ResultImportLayout,
    ResultLayoutDescription, RustEnumVariant, RustFieldLayout, RustLayout, RustLayoutDescription,
    RustLayoutProbe, RustParameterLayout, RustScalar, RustTaggedVariant, RustTupleElement,
    RustVariantLayout, VariantPayload,
};

/// The checked logical result of an ordinary export which transfers a live
/// instance. Its wire reply is ObjectLease (or Option<ObjectLease>), not a
/// user-visible value record. Only the exact closed view may be adopted.
#[derive(Debug, Clone, PartialEq, Eq, Schema)]
pub struct ObjectResultContract {
    pub address: String,
    pub identity: String,
    pub nullable: bool,
}

/// Offline snapshot of a compiled Rust import module. The separate lists
/// preserve unsupported layouts rather than pretending every contract is
/// representable in another language.
#[derive(Debug, Clone, PartialEq, Schema)]
pub struct ImportMetadata {
    pub contracts: Vec<ImportContract>,
    pub requests: Vec<ImportRequestLayout>,
    pub result_contracts: Vec<ResultImportContract>,
    pub result_layouts: Vec<ResultImportLayout>,
    /// Checked closed interface contracts for live objects. Older compiled
    /// function-only dependency snapshots have no object views. Omit the
    /// field in function-only exports to preserve their exact encoded form.
    pub object_interfaces: Option<Vec<ObjectInterface>>,
    /// Open declaration templates for source generation, never dispatch routes.
    /// Omitted by function-only and older packages.
    pub object_templates: Option<Vec<ObjectInterfaceTemplate>>,
    /// Logical results of exported functions transferring live instances.
    /// Omitted for snapshots containing only values or interface declarations.
    pub object_results: Option<Vec<ObjectResultContract>>,
}

/// Every address under `prefix` (`pipes:`, `yog:event/player/`; empty: all).
#[derive(Debug, Clone, Schema)]
pub struct List {
    pub prefix: String,
}

/// An address's descriptor.
#[derive(Debug, Clone, Schema)]
pub struct Describe {
    pub address: String,
}

/// The addresses implementing `interface`.
#[derive(Debug, Clone, Schema)]
pub struct Find {
    pub interface: String,
}

/// Allocate a process-unique namespace for a provider's live objects.
/// An exhausted namespace is never recycled.
#[derive(Debug, Clone, Schema)]
pub struct OpenObjectSpace {}

/// A live reference, not a serialized copy of the object.
/// The provider address is supplied by the import's contract. The space
/// distinguishes successive provider generations; the object identifies
/// the instance, while each retained reference has a separate lease.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Schema)]
pub struct ObjectLease {
    pub space: i64,
    pub object: i64,
    pub lease: i64,
    /// Fully qualified, closed interface/type contract.
    pub contract: String,
}

/// A borrowed live object argument, carrying its actual provider and view.
/// The sender retains the lease during dispatch; a receiver must acquire
/// independent authority before keeping the instance.
#[derive(Debug, Clone, PartialEq, Eq, Schema)]
pub struct ObjectArgument {
    pub provider: String,
    pub reference: ObjectLease,
}
