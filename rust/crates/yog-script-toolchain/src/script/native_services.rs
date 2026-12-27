//! Generate the native unit's typed service and event registration. The
//! real SDK decodes each request or event once before calling authored code.

use std::{collections::BTreeMap, fmt::Write};
use yog_script_build::native::{Provider, Scalar, Subscription, WireType};

pub(super) fn render(
    providers: &BTreeMap<String, Provider>,
    subscriptions: &[Subscription],
) -> Result<String, String> {
    let mut code = String::new();
    let mut register = String::from(
        "\n/// Registers this unit's native Yog Script services and events.\npub fn register(registry: &mut ::yog_api::Registry) {\n",
    );
    for (index, (address, provider)) in providers.iter().enumerate() {
        let (namespace, name) = address
            .split_once(':')
            .filter(|_| yog_ids::valid_id(address))
            .ok_or_else(|| format!("invalid native service address {address:?}"))?;
        if provider
            .parameters
            .iter()
            .map(|p| p.ty)
            .chain([provider.reply])
            .any(|ty| ty == WireType::Array(Scalar::Bool))
        {
            return Err(format!(
                "{address}: boolean arrays do not yet have a shared JVM/native service frame"
            ));
        }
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
        let _ = writeln!(
            register,
            "    registry.after::<{event}, ()>(|{event_parameter}, _cx| {symbol}({arguments}));"
        );
    }
}
