//! Merge the declaration side of verified dependency object contracts.
//! Closed dispatch entries remain separate from this source snapshot.

use std::collections::{BTreeMap, BTreeSet};

use yog_codegen_ys::object_import::ObjectImports;
use yog_script_analyze::{
    ObjectInterfaceTemplate, ast::DeclKind, describe_object_interface_identity,
    describe_object_interface_template, parse, system,
};

/// An SDK declaration is already present in every checker. Re-use it only
/// if the dependency's checked contract actually matches, not merely because
/// its namespace starts with System or Yog.
fn sdk_owned(template: &ObjectInterfaceTemplate) -> Result<bool, String> {
    let arity = template.generics.len();
    let mut namespace = Vec::new();
    let mut exists = false;
    for decl in system::DECLS.iter() {
        let (name, generics) = match &decl.kind {
            DeclKind::Namespace { path, body: None } => {
                namespace = path.iter().map(|name| name.text.as_str()).collect();
                continue;
            }
            DeclKind::Type { name, header, .. } => (name, &header.generics),
            DeclKind::Enum { name, generics, .. } => (name, generics),
            _ => continue,
        };
        if name.text != template.name {
            continue;
        }
        // The current checker indexes namespace by short name, even for
        // different generic arities. Do not shadow an SDK type in any arity.
        if namespace
            != template
                .namespace
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        {
            return Err(format!(
                "imported interface {} conflicts with the SDK namespace",
                template.identity
            ));
        }
        exists |= generics.iter().filter(|g| !g.lifetime).count() == arity;
    }
    if !exists {
        return Ok(false);
    }
    let source = "";
    let file = "SdkContract.ys";
    let parsed = parse(file, source);
    let sdk =
        describe_object_interface_template(file, source, &parsed.file, &[], &template.name, arity)
            .map_err(|detail| {
                format!(
                    "imported interface {} conflicts with the SDK: {detail}",
                    template.identity
                )
            })?;
    if &sdk != template {
        return Err(format!(
            "imported interface {} conflicts with the SDK contract",
            template.identity
        ));
    }
    Ok(true)
}

/// Paths are derived from complete nominal identities, independent of the
/// order or provider through which an interface was first discovered. Prefix
/// each identifier segment so filenames cannot become reserved device names.
pub(super) fn declaration_path(template: &ObjectInterfaceTemplate) -> String {
    let namespace = template
        .namespace
        .iter()
        .map(|name| format!("ns-{name}"))
        .collect::<Vec<_>>();
    let mut path = vec!["interfaces".to_owned()];
    path.extend(namespace);
    path.push(format!(
        "type-{}.{}.ys",
        template.name,
        template.generics.len()
    ));
    path.join("/")
}

pub(super) fn extend<'a>(
    generated: &mut BTreeMap<String, String>,
    dependencies: impl IntoIterator<Item = &'a ObjectImports>,
) -> Result<(), String> {
    let mut templates = BTreeMap::new();
    let mut paths = BTreeSet::new();
    // The current checker still indexes nominal types by name and arity.
    // Refuse ambiguous short identities explicitly until that index itself
    // becomes namespace-qualified. Never bind a same-named interface at random.
    let mut short_names = BTreeMap::new();
    for objects in dependencies {
        for template in objects.templates() {
            if let Some(previous) = templates.insert(template.identity.as_str(), template) {
                if previous != template {
                    return Err(format!(
                        "conflicting dependency interface {}",
                        template.identity
                    ));
                }
                continue;
            }
            if sdk_owned(template)? {
                continue;
            }
            if let Some(previous) = short_names.insert(template.name.as_str(), template)
                && previous.namespace != template.namespace
            {
                return Err(format!(
                    "ambiguous dependency interface identity: {} and {}",
                    previous.identity, template.identity
                ));
            }
            // The emitter checks every identifier before we derive its path.
            let file = objects.declaration(&template.identity)?;
            let path = declaration_path(template);
            if !paths.insert(path.to_lowercase()) || generated.insert(path, file.source).is_some() {
                return Err(format!(
                    "conflicting generated interface path for {}",
                    template.identity
                ));
            }
        }
    }
    Ok(())
}

/// Resolve every generated declaration with the same project checker, and
/// compare its canonical contract before native lowering. This also rejects
/// a source which would shadow a dependency interface in the current flat
/// nominal index. Source order is not member identity.
pub(super) fn verify<'a>(
    authored: &[super::NativeSource<'_>],
    generated: &BTreeMap<String, String>,
    dependencies: impl IntoIterator<Item = &'a ObjectImports>,
) -> Result<(), String> {
    let dependencies: Vec<_> = dependencies.into_iter().collect();
    let templates: BTreeMap<_, _> = dependencies
        .iter()
        .copied()
        .flat_map(ObjectImports::templates)
        .filter_map(|template| {
            let path = declaration_path(template);
            generated
                .get(&path)
                .map(|source| (path, (template, source)))
        })
        .collect();
    if templates.is_empty()
        && dependencies
            .iter()
            .all(|objects| objects.views().next().is_none())
    {
        return Ok(());
    }
    let sources: Vec<_> = authored
        .iter()
        .map(|file| (file.name, file.text))
        .chain(
            generated
                .iter()
                .map(|(name, source)| (name.as_str(), source.as_str())),
        )
        .map(|(name, source)| {
            (
                name,
                yog_script_analyze::declarations(name, source, yog_script_analyze::Env::default()),
            )
        })
        .collect();
    for (path, (template, source)) in templates {
        let parsed = parse(&path, source);
        let others: Vec<_> = sources
            .iter()
            .filter(|(name, _)| *name != path)
            .map(|(_, declarations)| declarations.as_slice())
            .collect();
        let mut actual = describe_object_interface_template(
            &path,
            source,
            &parsed.file,
            &others,
            &template.name,
            template.generics.len(),
        )
        .map_err(|detail| {
            format!(
                "cannot resolve imported interface {}: {detail}",
                template.identity
            )
        })?;
        let mut expected = template.clone();
        actual.members.sort_by_key(|member| member.signature());
        expected.members.sort_by_key(|member| member.signature());
        if actual != expected {
            return Err(format!(
                "generated interface {} differs from its dependency contract",
                template.identity
            ));
        }
    }
    let all: Vec<_> = sources
        .iter()
        .map(|(_, declarations)| declarations.as_slice())
        .collect();
    let mut checked = BTreeMap::new();
    for objects in dependencies {
        for expected in objects.views() {
            let actual = if let Some(actual) = checked.get(&expected.identity) {
                actual
            } else {
                let mut actual = describe_object_interface_identity(&expected.identity, &all)
                    .map_err(|detail| {
                        format!(
                            "cannot resolve closed interface {}: {detail}",
                            expected.identity
                        )
                    })?;
                actual
                    .members
                    .sort_by_key(|member| member.dispatch_signature());
                checked.entry(expected.identity.clone()).or_insert(actual)
            };
            let mut expected = expected.clone();
            expected
                .members
                .sort_by_key(|member| member.dispatch_signature());
            if actual != &expected {
                return Err(format!(
                    "closed interface {} differs from its dependency contract",
                    expected.identity
                ));
            }
        }
    }
    Ok(())
}
