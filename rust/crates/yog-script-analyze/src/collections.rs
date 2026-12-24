//! Collection identity from the bundled library, not from an unqualified
//! name supplied by an authored project.
use crate::{Type, Types, ast};

use yog_script_ids::system::READ_ONLY_LIST;

/// The collection contracts with an explicit compiler storage model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionKind {
    List,
    ReadOnlyList,
}

/// Compact availability of the unshadowed library contracts in a checked file.
#[derive(Clone, Copy, Debug, Default)]
pub struct CollectionKinds {
    list: bool,
    read_only_list: bool,
}

impl CollectionKinds {
    pub(crate) fn resolve(is_library: impl Fn(&str) -> bool) -> Self {
        Self {
            list: is_library(yog_script_ids::system::LIST),
            read_only_list: is_library(READ_ONLY_LIST),
        }
    }

    fn kind(self, name: &str) -> Option<CollectionKind> {
        match name {
            yog_script_ids::system::LIST if self.list => Some(CollectionKind::List),
            READ_ONLY_LIST if self.read_only_list => Some(CollectionKind::ReadOnlyList),
            _ => None,
        }
    }

    /// The resolved collection and its exact element type.
    pub fn checked(self, ty: &Type) -> Option<(CollectionKind, &Type)> {
        let Type::Own(name, args) = ty else {
            return None;
        };
        let [item] = args.as_slice() else {
            return None;
        };
        Some((self.kind(name)?, item))
    }

    /// The corresponding authored type, restricted to unambiguous simple names.
    pub fn written(self, ty: &ast::Type) -> Option<(CollectionKind, &ast::Type)> {
        let ast::TypeKind::Path { path, args } = &ty.kind else {
            return None;
        };
        let [name] = path.as_slice() else {
            return None;
        };
        let [item] = args.as_slice() else {
            return None;
        };
        Some((self.kind(&name.text)?, item))
    }
}

impl Types {
    /// Collection contracts that are known to originate in the bundled library.
    pub fn collections(&self) -> CollectionKinds {
        self.collections
    }
}
