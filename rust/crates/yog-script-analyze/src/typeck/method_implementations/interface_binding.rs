//! Bind authored interface method slots before navigation. The slot is
//! identified by its declaring interface, closed arguments and checked signature;
//! a short implementation may occupy only one remaining slot.

use super::Type;
use super::{Checker, Exact, Instance, Member, Members, owner_args};
use crate::ast::{Decl, Modifier};
use crate::semantic::SymbolSource;
use crate::typeck::InterfaceMethodSlot;
use yog_ids::script_problem;

pub(super) struct InterfaceSlot<'a, 'b> {
    pub(super) declaration: &'b Member<'a>,
    pub(super) args: Vec<Type>,
    signature: Exact,
    pub(super) implementation: Option<&'b Member<'a>>,
}

pub(super) struct InterfaceBinding<'a, 'b> {
    pub(super) slots: Vec<InterfaceSlot<'a, 'b>>,
    ambiguous: Vec<&'b Member<'a>>,
}

impl Checker<'_, '_, '_> {
    pub(super) fn interface_binding<'a, 'b>(
        &mut self,
        index: &'b Members<'a>,
        chain: &[Instance],
    ) -> Option<InterfaceBinding<'a, 'b>> {
        let mut slots = Vec::new();
        for (key, args) in self.introduced_interface_instances(chain.first()?)? {
            // A missing declaration is not a resolved contract.
            let Some(members) = index.get(&key) else {
                continue;
            };
            for declaration in members.iter().filter(|m| !m.decl.has(Modifier::Static)) {
                let Some(signature) = self.implementation_signature(declaration, &args) else {
                    continue;
                };
                slots.push(InterfaceSlot {
                    declaration,
                    args: args.clone(),
                    signature,
                    implementation: None,
                });
            }
        }
        let mut binding = InterfaceBinding {
            slots,
            ambiguous: Vec::new(),
        };
        for (key, args) in chain {
            let Some(members) = index.get(key) else {
                continue;
            };
            // Explicit bodies claim their contracts independently of source order.
            for member in members
                .iter()
                .filter(|m| m.method.explicit.is_some() && !m.decl.has(Modifier::Static))
            {
                let Some(expected) = self.explicit_interface(member, args) else {
                    continue;
                };
                let Some(signature) = self.implementation_signature(member, args) else {
                    continue;
                };
                binding.bind(member, &signature, Some(&expected));
            }
            for member in members.iter().filter(|m| {
                m.method.explicit.is_none()
                    && m.decl.has(Modifier::Public)
                    && !m.decl.has(Modifier::Static)
            }) {
                let Some(signature) = self.implementation_signature(member, args) else {
                    continue;
                };
                binding.bind(member, &signature, None);
            }
        }
        Some(binding)
    }
}

impl<'a, 'b> InterfaceBinding<'a, 'b> {
    fn bind(&mut self, member: &'b Member<'a>, signature: &Exact, expected: Option<&Type>) {
        let mut eligible = self.slots.iter_mut().filter(|slot| {
            slot.implementation.is_none()
                && slot.declaration.method.name.text == member.method.name.text
                && signature.same_signature(&slot.signature)
                && expected.is_none_or(|expected| {
                    *expected == Type::Own(slot.declaration.owner.name.clone(), slot.args.clone())
                })
        });
        let Some(slot) = eligible.next() else { return };
        if eligible.next().is_some() {
            self.ambiguous.push(member);
        } else {
            slot.implementation = Some(member);
        }
    }
}

impl Checker<'_, '_, '_> {
    pub(in crate::typeck) fn check_interface_bindings(
        &mut self,
        current: &[Decl],
        others: &[&[Decl]],
    ) {
        let mut index = Members::new();
        self.collect_implementation_members(&crate::system::DECLS, None, &mut index);
        self.collect_implementation_members(current, Some(SymbolSource::Current), &mut index);
        for (i, decls) in others.iter().enumerate() {
            self.collect_implementation_members(decls, Some(SymbolSource::Other(i)), &mut index);
        }
        for (owner, members) in &index {
            if self
                .own
                .of_key(owner)
                .is_none_or(|own| own.library && !self.types.library_native_loan(&owner.name))
            {
                continue;
            }
            if let Some(instances) =
                self.introduced_interface_instances(&(owner.clone(), owner_args(owner)))
            {
                let interfaces = instances
                    .iter()
                    .map(|(key, args)| {
                        self.qualified_slot_type(&Type::Own(key.name.clone(), args.clone()))
                    })
                    .collect();
                self.types
                    .interface_instances
                    .insert((owner.name.clone(), owner.arity), interfaces);
            }
            if self.implementation_interface(owner) {
                for member in members.iter().filter(|m| !m.decl.has(Modifier::Static)) {
                    let args = owner_args(owner);
                    if let Some(signature) = self.implementation_signature(member, &args) {
                        let slot = self.checked_slot(member, &args, &signature);
                        self.types
                            .interface_methods
                            .insert((owner.name.clone(), owner.arity, member.ordinal), slot);
                    }
                }
                continue;
            }
            let Some(chain) = self.implementation_class_chain((owner.clone(), owner_args(owner)))
            else {
                continue;
            };
            let Some(binding) = self.interface_binding(&index, &chain) else {
                continue;
            };
            for slot in &binding.slots {
                if let Some(member) = slot.implementation
                    && member.owner == *owner
                {
                    let identity = self.checked_slot(slot.declaration, &slot.args, &slot.signature);
                    self.types
                        .interface_methods
                        .insert((owner.name.clone(), owner.arity, member.ordinal), identity);
                }
            }
            // The older inheritance check only compares names. For an exact
            // inspected authored contract, a same-name but mismatched body
            // must not satisfy the interface (including return and pass mode).
            if self.own.of_key(owner).is_some_and(|own| !own.is_abstract)
                && binding.ambiguous.is_empty()
                && members
                    .iter()
                    .any(|m| m.origin == Some(SymbolSource::Current))
            {
                for slot in &binding.slots {
                    if slot.implementation.is_some()
                        || slot.declaration.method.body.is_some()
                        || slot.declaration.origin.is_none()
                    {
                        continue;
                    }
                    let name = &slot.declaration.method.name.text;
                    // Report only a body resembling the slot by name; the
                    // existing missing-member diagnostic handles truly absent bodies.
                    if let Some(member) = members.iter().find(|m| {
                        m.method.name.text == *name
                            && m.method.body.is_some()
                            && m.origin == Some(SymbolSource::Current)
                    }) {
                        self.report.error(script_problem::INHERIT, member.method.name.span,
                            format!("no exact implementation of {}.{} with the declared parameter and result types and passing modes",
                                self.qualified_slot_type(&Type::Own(slot.declaration.owner.name.clone(), slot.args.clone())), name));
                    }
                }
            }
            for member in binding.ambiguous {
                // Inherited bodies belong to another declaration; its own check
                // diagnoses them. Here only report the current class's alias.
                if member.origin == Some(SymbolSource::Current) && member.owner == *owner {
                    self.report.error(script_problem::INHERIT, member.method.name.span,
                        "multiple unclaimed interface methods match this implementation; qualify all but at most one");
                }
            }
        }
    }
}

impl Checker<'_, '_, '_> {
    fn checked_slot(
        &self,
        member: &Member<'_>,
        args: &[Type],
        signature: &Exact,
    ) -> InterfaceMethodSlot {
        InterfaceMethodSlot {
            declaring_interface: self
                .qualified_slot_type(&Type::Own(member.owner.name.clone(), args.to_vec())),
            method: member.method.name.text.clone(),
            generics: signature.generics,
            parameters: signature
                .params
                .iter()
                .map(|ty| self.qualified_slot_type(ty))
                .collect(),
            passes: signature.passes.clone(),
            result: self.qualified_slot_type(&signature.result),
            declaration_index: member.ordinal,
            library: member.origin.is_none(),
        }
    }

    pub(in crate::typeck) fn qualified_slot_type(&self, ty: &Type) -> Type {
        match ty {
            Type::Own(name, args) => {
                let mut path = self.ns_of(name);
                path.push(name.clone());
                Type::Own(
                    path.join("."),
                    args.iter()
                        .map(|arg| self.qualified_slot_type(arg))
                        .collect(),
                )
            }
            Type::Array(inner, rank) => {
                Type::Array(Box::new(self.qualified_slot_type(inner)), *rank)
            }
            Type::Nullable(inner) => Type::Nullable(Box::new(self.qualified_slot_type(inner))),
            Type::Tuple(items, _) => Type::Tuple(
                items
                    .iter()
                    .map(|item| self.qualified_slot_type(item))
                    .collect(),
                vec![None; items.len()],
            ),
            Type::Fn(params, result) => Type::Fn(
                params
                    .iter()
                    .map(|param| self.qualified_slot_type(param))
                    .collect(),
                Box::new(self.qualified_slot_type(result)),
            ),
            other => other.clone(),
        }
    }
}
