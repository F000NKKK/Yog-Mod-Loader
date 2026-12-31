//! Plan promotion only for concrete local bindings that reach a verified
//! live interface boundary. Non-escaping classes keep inline native storage.
use super::{CheckedViews, Result, argument_views, checked_lineage, owner_interfaces, render};
use crate::native::project::CheckedSnapshot;
use std::collections::BTreeMap;
use yog_script_analyze::{ObjectClassSlots, Type, ast::DeclKind};

#[derive(Default)]
pub(in crate::native) struct LocalOwners {
    /// Checked declaration identity, not a local's spelling.
    pub bindings: BTreeMap<usize, String>,
    pub owners: BTreeMap<String, String>,
    pub code: String,
    pub views: Vec<(Type, String)>,
}

pub(in crate::native) fn plan(
    snapshot: &CheckedSnapshot<'_>,
    imported: &CheckedViews,
    imported_lineage: &BTreeMap<String, Type>,
    generated: &BTreeMap<String, String>,
) -> Result<LocalOwners> {
    let mut result = LocalOwners::default();
    let mut classes = BTreeMap::<String, ObjectClassSlots>::new();
    for (file, unit) in &snapshot.checked {
        if generated.contains_key(file.name) {
            continue;
        }
        for loan in unit.types.interface_loans() {
            if !imported_lineage.values().any(|ty| ty == &loan.callee) {
                continue;
            }
            // Parameter-only views are included in the exact checked graph.
            if !imported.values().any(|view| view.receiver == loan.contract) {
                continue;
            }
            let Type::Own(identity, arguments) = &loan.actual else {
                continue;
            };
            let simple = identity.rsplit('.').next().ok_or("missing class name")?;
            let Some((index, (file, checked))) = snapshot.checked.iter().enumerate().find(|(_, (file, unit))| {
                !generated.contains_key(file.name) && unit.file.decls.iter().any(|decl| {
                    matches!(&decl.kind, DeclKind::Type { name, word, .. } if name.text == simple && word.text == "class")
                })
            }) else { continue };
            if !arguments.is_empty() {
                return Err(
                    "native live class loan requires a closed non-generic implementation".into(),
                );
            }
            if !classes.contains_key(identity) {
                let others = snapshot
                    .declarations
                    .iter()
                    .enumerate()
                    .filter_map(|(i, decls)| (i != index).then_some(decls.as_slice()))
                    .collect::<Vec<_>>();
                let class = yog_script_analyze::describe_object_class_slots(
                    file.name,
                    file.text,
                    &checked.file,
                    &others,
                    simple,
                )?;
                if &class.identity != identity {
                    return Err("native live class loan does not identify the exact authored implementation".into());
                }
                classes.insert(identity.clone(), class);
            }
            let class = &classes[identity];
            if !class
                .views
                .iter()
                .any(|view| view.receiver == loan.contract)
            {
                return Err("native live class loan lacks the exact interface contract".into());
            }
            if result
                .bindings
                .insert(loan.binding, simple.to_owned())
                .is_some_and(|previous| previous != simple)
            {
                return Err("conflicting local class ownership plan".into());
            }
        }
    }
    if classes.is_empty() {
        return Ok(result);
    }
    let classes = classes.into_values().collect::<Vec<_>>();
    let declarations = snapshot
        .declarations
        .iter()
        .map(Vec::as_slice)
        .collect::<Vec<_>>();
    let mut views = classes
        .iter()
        .flat_map(|class| class.views.iter())
        .map(|view| (view.identity.clone(), view.clone()))
        .collect::<CheckedViews>();
    argument_views(&mut views, &declarations)?;
    let lineage = checked_lineage(&views, &declarations)?;
    result.owners = owner_interfaces(&views, &lineage)?;
    let (code, names) = render(&classes, &views, &lineage)?;
    result.views = views
        .values()
        .map(|view| {
            (
                view.receiver.clone(),
                format!("__yog_authored_owners::{}", names[&view.identity]),
            )
        })
        .collect();
    result.code = format!("mod __yog_authored_owners {{\nuse super::*;\n{code}\n}}\n");
    Ok(result)
}
