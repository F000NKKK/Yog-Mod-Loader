//! Collection identity from the bundled library, not from an unqualified
//! name supplied by an authored project.
use crate::{Type, Types, ast};

use yog_script_ids::system::{ENUMERABLE, READ_ONLY_COLLECTION, READ_ONLY_LIST};

/// The collection contracts with an explicit compiler storage model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionKind {
    List,
    ReadOnlyList,
    ReadOnlyCollection,
    Enumerable,
}

/// Compact availability of the unshadowed library contracts in a checked file.
#[derive(Clone, Copy, Debug, Default)]
pub struct CollectionKinds {
    list: bool,
    read_only_list: bool,
    read_only_collection: bool,
    enumerable: bool,
    dictionary: bool,
}

impl CollectionKinds {
    pub(crate) fn resolve(is_library: impl Fn(&str, usize) -> bool) -> Self {
        Self {
            list: is_library(yog_script_ids::system::LIST, 1),
            read_only_list: is_library(READ_ONLY_LIST, 1),
            read_only_collection: is_library(READ_ONLY_COLLECTION, 1),
            enumerable: is_library(ENUMERABLE, 1),
            dictionary: is_library(yog_script_ids::system::DICTIONARY, 2),
        }
    }

    fn kind(self, name: &str) -> Option<CollectionKind> {
        match name {
            yog_script_ids::system::LIST if self.list => Some(CollectionKind::List),
            READ_ONLY_LIST if self.read_only_list => Some(CollectionKind::ReadOnlyList),
            READ_ONLY_COLLECTION if self.read_only_collection => {
                Some(CollectionKind::ReadOnlyCollection)
            }
            ENUMERABLE if self.enumerable => Some(CollectionKind::Enumerable),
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

    /// The unshadowed bundled Dictionary and its exact checked key/value types.
    pub fn dictionary(self, ty: &Type) -> Option<(&Type, &Type)> {
        let Type::Own(name, args) = ty else {
            return None;
        };
        let [key, value] = args.as_slice() else {
            return None;
        };
        (self.dictionary && name == yog_script_ids::system::DICTIONARY).then_some((key, value))
    }

    /// The corresponding authored dictionary type, restricted to an unambiguous name.
    pub fn written_dictionary(self, ty: &ast::Type) -> Option<(&ast::Type, &ast::Type)> {
        let ast::TypeKind::Path { path, args } = &ty.kind else {
            return None;
        };
        let [name] = path.as_slice() else { return None };
        let [key, value] = args.as_slice() else {
            return None;
        };
        (self.dictionary && name.text == yog_script_ids::system::DICTIONARY).then_some((key, value))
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
