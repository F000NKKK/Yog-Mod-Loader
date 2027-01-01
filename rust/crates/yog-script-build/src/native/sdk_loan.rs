//! SDK loans are checked library contracts backed by one shared native trait.
//! The normal analyzer slot, not a string or the source's import spelling,
//! authorizes each method. No owner handle or wire export is created.
use super::Result;
use yog_script_analyze::{
    Type, Types,
    ast::{Decl, DeclKind},
    system,
};

pub(super) struct Contract {
    name: &'static str,
    namespace: &'static [&'static str],
    pub(super) carrier: &'static str,
}

pub(super) fn contract(types: &Types, name: &str) -> Option<Contract> {
    if !types.library_native_loan(name) {
        return None;
    }
    yog_script_ids::system::NATIVE_LOANS
        .iter()
        .find_map(|&(declared, namespace, carrier)| {
            (declared == name).then_some(Contract {
                name: declared,
                namespace,
                carrier,
            })
        })
}

impl Contract {
    pub(super) fn identity(&self) -> String {
        self.namespace
            .iter()
            .copied()
            .chain([self.name])
            .collect::<Vec<_>>()
            .join(".")
    }

    fn declaration(&self) -> Result<&'static Decl> {
        let mut namespace = Vec::new();
        for decl in system::DECLS.iter() {
            match &decl.kind {
                DeclKind::Namespace { path, body: None } => {
                    namespace = path.iter().map(|n| n.text.as_str()).collect();
                }
                DeclKind::Type { word, name, .. }
                    if word.text == "interface"
                        && name.text == self.name
                        && namespace == self.namespace =>
                {
                    return Ok(decl);
                }
                _ => {}
            }
        }
        Err("missing checked SDK loan declaration".into())
    }

    pub(super) fn method(
        &self,
        types: &Types,
        method: &str,
        overload: usize,
    ) -> Result<(String, bool)> {
        let decl = self.declaration()?;
        let ordinal = super::class::interfaces::declaration_ordinal(decl, method, overload)?;
        let slot = types
            .interface_method(self.name, 0, ordinal)
            .ok_or("missing SDK loan slot")?;
        if !slot.library
            || slot.declaring_interface != Type::Own(self.identity(), vec![])
            || slot.method != method
        {
            return Err("SDK loan call differs from the checked declaring contract".into());
        }
        let (_, readonly) = super::class::interfaces::call_slot(decl, slot)?;
        // SDK traits use the same Rust spelling as the code generator. Avoid
        // erasing overload identity into the same Rust method name.
        let DeclKind::Type { body, .. } = &decl.kind else {
            unreachable!()
        };
        let rust_name = yog_codegen::snake(method);
        let same = body.iter().filter(|d| matches!(&d.kind, DeclKind::Method(m) if yog_codegen::snake(&m.name.text) == rust_name)).count();
        if same != 1 || overload != 0 {
            return Err("SDK loan method requires a distinct Rust carrier name".into());
        }
        Ok((rust_name, readonly))
    }
}
