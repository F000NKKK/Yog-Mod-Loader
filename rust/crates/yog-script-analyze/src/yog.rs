//! Yog's surface as compiled code writes it (`yog-event`'s Java records,
//! `dev.yog.bus`): a service's record called, an event's listened to, a
//! payload's fields read.

pub use yog_event::bounded_integer;
use yog_event::java;

use crate::typeck::surface::SURFACE;

/// A Yog method's call in Java.
pub struct Service {
    /// Its record, in full (`dev.yog.bus.YogServices.Chat.Broadcast`).
    pub record: String,
    /// It's a handle's (`player.Teleport(…)`): the handle is the record's
    /// first field.
    pub on_handle: bool,
    /// The generated request entry for script arrays, when the wire contains raw bytes.
    pub script_call: Option<&'static str>,
}

/// Group (or handle) `group`'s method `method`.
pub fn service(group: &str, method: &str) -> Option<Service> {
    let m = SURFACE.groups.get(group)?.methods.get(method)?.first()?;
    Some(Service {
        record: format!(
            "{}.{}.{}",
            java::PACKAGE,
            java::SERVICES,
            java::record_path(m.domain, method)
        ),
        on_handle: m.on_handle,
        script_call: m
            .params
            .iter()
            .any(|f| matches!((f.shape)(), yog_data::Shape::Bytes))
            .then_some(java::SCRIPT_BYTES_CALL),
    })
}

/// Native service parameters keep the actual SDK wire shape as well as the
/// script type, so lowering cannot silently change unsigned widths or keys.
pub struct NativeService {
    pub rust_type: String,
    pub fields: Vec<(String, yog_data::Shape, crate::Type)>,
    pub reply: yog_data::Shape,
    pub result: crate::Type,
    pub on_handle: bool,
}

/// Resolve only an unambiguous method of the shared SDK surface.
pub fn native_service(group: &str, name: &str) -> Option<NativeService> {
    let methods = SURFACE.groups.get(group)?.methods.get(name)?;
    let [method] = methods.as_slice() else {
        return None;
    };
    let descriptor = yog_event::services()
        .into_iter()
        .find(|s| s.address == method.address)?;
    let path = descriptor.rust_path()?;
    let yog_data::Shape::Struct(shape) = descriptor.shape else {
        return None;
    };
    Some(NativeService {
        rust_type: format!("::yog_api::event::{path}"),
        fields: shape
            .fields
            .iter()
            .map(|f| {
                let shape = (f.shape)();
                let ty = crate::Type::of_request_shape(&shape);
                (f.name.to_owned(), shape, ty)
            })
            .collect(),
        result: crate::Type::of_shape(&descriptor.reply),
        reply: descriptor.reply,
        on_handle: method.on_handle,
    })
}

/// A record's schema is shared with the checker, symbols and Java bus.
pub fn native_record_shape(name: &str) -> Option<yog_data::schema::StructShape> {
    SURFACE.structs.get(name).cloned()
}

/// Resolve an authored record projection by the same spelling as the
/// checker. The returned Rust field, wire shape and script type agree.
pub fn native_record_field(
    name: &str,
    field: &str,
) -> Option<(&'static str, yog_data::Shape, crate::Type)> {
    let field = SURFACE
        .structs
        .get(name)?
        .fields
        .iter()
        .find(|f| yog_codegen::pascal(f.name) == field)?;
    let shape = (field.shape)();
    let ty = crate::Type::of_shape(&shape);
    Some((field.name, shape, ty))
}

/// Group `group`'s event `name`'s record, in full (`…YogEvents.Block.Break`).
pub fn event(group: &str, name: &str) -> Option<String> {
    let plane = SURFACE.groups.get(group)?.planes.get(name)?;
    Some(format!(
        "{}.{}.{}",
        java::PACKAGE,
        java::EVENTS,
        java::record_path(plane, name)
    ))
}

/// A native event and its checked payload, from the common event catalog.
#[derive(Clone, Debug)]
pub struct NativeEvent {
    pub rust_type: String,
    pub arguments: String,
    pub keyed: bool,
    pub fields: Vec<NativeEventField>,
}

/// The exact schema field and the type exposed by the Yog Script checker.
#[derive(Clone, Debug)]
pub struct NativeEventField {
    pub name: String,
    pub rust_name: String,
    pub ty: crate::Type,
    /// Whether a narrower or unsigned Rust integer needs widening/bit conversion.
    pub needs_cast: bool,
    /// A concrete UTF-8 string in the decoded SDK record (not an atom ID).
    pub borrow_text: bool,
}

/// Resolves the same group/member pair as the JVM backend. Keyed events
/// still require an explicit key at registration time.
pub fn native_event(group: &str, name: &str) -> Option<NativeEvent> {
    let g = SURFACE.groups.get(group)?;
    let plane = g.planes.get(name)?;
    let arguments = g.events.get(name)?.clone();
    let event = yog_event::all()
        .into_iter()
        .find(|e| e.plane == *plane && e.name == name)?;
    let path = event.rust_type()?.split_whitespace().collect::<String>();
    let yog_data::Shape::Struct(shape) = event.shape else {
        return None;
    };
    Some(NativeEvent {
        rust_type: format!("::yog_api::event::{path}"),
        arguments,
        keyed: event.key.is_some(),
        fields: shape
            .fields
            .iter()
            .map(|f| {
                let shape = (f.shape)();
                let ty = crate::Type::of_shape(&shape);
                let needs_cast = match (&shape, &ty) {
                    (yog_data::Shape::Int { min, max }, crate::Type::I32) => {
                        (*min, *max) != (i64::from(i32::MIN), i64::from(i32::MAX))
                    }
                    (yog_data::Shape::Int { min, max }, crate::Type::I64) => {
                        (*min, *max) != (i64::MIN, i64::MAX)
                    }
                    _ => false,
                };
                NativeEventField {
                    name: yog_codegen::pascal(f.name),
                    rust_name: f.name.to_owned(),
                    ty,
                    needs_cast,
                    borrow_text: matches!(shape, yog_data::Shape::Str),
                }
            })
            .collect(),
    })
}

/// A payload type's Java class: an event's arguments' record, a struct's.
pub fn data(name: &str) -> Option<String> {
    if let Some((plane, event)) = SURFACE.args_planes.get(name) {
        return Some(format!(
            "{}.{}.{}",
            java::PACKAGE,
            java::EVENTS,
            java::record_path(plane, event)
        ));
    }
    let s = SURFACE.structs.get(name)?;
    Some(format!("{}.{}.{}", java::PACKAGE, java::TYPES, s.name))
}

/// A payload field written `name` in a source (`PlayerName`): its Java
/// accessor's name (`playerName`).
pub fn field(name: &str) -> String {
    java::field(&yog_codegen::snake(name))
}

/// Whether `name` is a handle (`Player`, `Entity`, `World`): in Java, its
/// subject (a string).
pub fn is_handle(name: &str) -> bool {
    yog_event::SUBJECTS.iter().any(|(_, h)| *h == name)
}

/// The world's handle's name (`World`): its type's own.
pub fn world() -> &'static str {
    handle_name::<yog_event::World>()
}

/// The player's handle's name (`Player`): its type's own.
pub fn player() -> &'static str {
    handle_name::<yog_event::Player>()
}

/// Handle type `T`'s name, as Yog Script names it: its Rust type's own.
fn handle_name<T>() -> &'static str {
    let full = std::any::type_name::<T>();
    full.rsplit(yog_script_ids::rust::PATH_SEP)
        .next()
        .unwrap_or(full)
}
