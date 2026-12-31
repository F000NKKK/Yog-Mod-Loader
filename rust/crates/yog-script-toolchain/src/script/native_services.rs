//! Generate the native unit's typed service and event registration. The
//! real SDK decodes each request or event once before calling authored code.

use std::{collections::BTreeMap, fmt::Write};
use yog_script_build::native::{Provider, Subscription};

pub(super) fn render(
    providers: &BTreeMap<String, Provider>,
    subscriptions: &[Subscription],
    object_owners: bool,
) -> Result<String, String> {
    let mut code = String::new();
    let mut register = String::from(
        "\n/// Registers this unit's native Yog Script services and events.\npub fn register(registry: &mut ::yog_api::Registry) {\n",
    );
    if object_owners {
        register.push_str("    assert!(__yog_authored_owners::__yog_register_object_methods(registry), \"native object route registration failed\");\n");
    }
    for (index, (address, provider)) in providers.iter().enumerate() {
        let (namespace, name) = address
            .split_once(':')
            .filter(|_| yog_ids::valid_id(address))
            .ok_or_else(|| format!("invalid native service address {address:?}"))?;
        let request = format!("__YogNativeRequest{index}");
        let handler = format!("__yog_native_handler_{index}");
        let reply = provider.reply;
        let symbol = &provider.symbol;
        let mut arguments = Vec::new();
        let _ = writeln!(
            code,
            "\n#[derive(::yog_api::yog_data::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct {request} {{"
        );
        for (i, parameter) in provider.parameters.iter().enumerate() {
            let field = format!("arg_{i}");
            let _ = writeln!(
                code,
                "    #[data(rename = {:?})]\n    {field}: {},",
                parameter.name, parameter.ty
            );
            arguments.push(format!("args.{field}"));
        }
        code.push_str("}\n");
        let args = arguments.join(", ");
        let binding = if args.is_empty() { "_args" } else { "args" };
        let _ = writeln!(
            code,
            "unsafe extern \"C\" fn {handler}(_ud: *mut ::std::ffi::c_void, payload: ::yog_api::YogBytes, reply: *const ::yog_api::YogReply) -> ::yog_api::YogStatus {{\n    unsafe {{ ::yog_api::__yog_serve::<{request}, {reply}>(payload, reply, |{binding}| {symbol}({args})) }}\n}}"
        );
        let _ = writeln!(
            register,
            "    registry.provide_export({namespace:?}, &::yog_api::YogExportEntry {{ name: {name:?}, handler: {handler}, doc: \"\", shapes: || (<{request} as ::yog_api::Schema>::shape(), <{reply} as ::yog_api::Schema>::shape()), implements: &[] }});"
        );
    }
    render_events(&mut register, subscriptions);
    register.push_str("}\n");
    code.push_str(&register);
    Ok(code)
}

fn render_events(register: &mut String, subscriptions: &[Subscription]) {
    // The real SDK event type supplies the same decoder and address as a
    // handwritten Rust handler. No numeric event ID or duplicated schema.
    // Each registration owns one instance per authored mod. Clone only the
    // Arc at setup; the callback borrows the state under a synchronous lock.
    let mut states = BTreeMap::new();
    for state in subscriptions.iter().filter_map(|s| s.state.as_deref()) {
        let index = states.len();
        if let std::collections::btree_map::Entry::Vacant(slot) = states.entry(state) {
            slot.insert(index);
            let _ = writeln!(
                register,
                "    let state_{index} = ::std::sync::Arc::new(::std::sync::Mutex::new({state}::new()));"
            );
        }
    }
    for subscription in subscriptions {
        let event = &subscription.rust_type;
        let symbol = &subscription.symbol;
        let arguments = subscription
            .fields
            .iter()
            .map(|field| {
                let name = &field.rust_name;
                if field.borrow_text {
                    format!("event.{name}.as_str()")
                } else if field.needs_cast {
                    format!("event.{name} as {}", field.ty)
                } else {
                    format!("event.{name}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let event_parameter = if arguments.is_empty() {
            "_event"
        } else {
            "event"
        };
        if let Some(state) = &subscription.state {
            let index = states[state.as_str()];
            // The SDK logs the original panic. Poisoned state stays disabled
            // without repeating a panic and flooding the server log.
            let _ = writeln!(
                register,
                "    {{ let state = ::std::sync::Arc::clone(&state_{index}); registry.after::<{event}, ()>(move |{event_parameter}, _cx| {{ #[allow(unused_mut)] if let Ok(mut instance) = state.lock() {{ instance.{symbol}({arguments}); }} }}); }}"
            );
        } else {
            let _ = writeln!(
                register,
                "    registry.after::<{event}, ()>(|{event_parameter}, _cx| {symbol}({arguments}));"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_object_owner_routes_register_even_without_service_exports() {
        let registration = render(&BTreeMap::new(), &[], true).unwrap();
        assert_eq!(
            registration
                .matches("__yog_authored_owners::__yog_register_object_methods(registry)")
                .count(),
            1
        );
        assert!(registration.contains("assert!("));
        assert!(
            !render(&BTreeMap::new(), &[], false)
                .unwrap()
                .contains("__yog_authored_owners")
        );
    }
}
