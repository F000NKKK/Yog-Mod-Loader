//! Yog's surface as a `.ys` sees it, made from yog-event's own description
//! (what Java's and the Rust API's are made from): the handles (`Player`,
//! `Entity`, `World`), each action whose first field is a handle's subject
//! its method without that field; every other action a static method of
//! its domain's group (`Chat.Broadcast`, `Client.Control.Attack`); and the
//! structs and enums the actions answer with, as types.

use std::collections::HashMap;

use yog_data::Shape;
use yog_data::schema::{EnumShape, Field, StructShape};
use yog_sync::LazyLock;

/// A method of a group: its parameters (by name) and its answer.
#[derive(Clone)]
pub(crate) struct YogMethod {
    pub params: Vec<Field>,
    pub reply: Shape,
    /// The domain it's from (`chat`, `client/control`): where its record is.
    pub domain: &'static str,
    /// Its address on the bus.
    pub address: &'static str,
    pub on_handle: bool,
}

/// A handle's or a domain's methods, by name (overloads side by side), and
/// its events: each one's arguments' type (`Player.JoinArgs`).
#[derive(Default)]
pub(crate) struct Group {
    pub methods: HashMap<String, Vec<YogMethod>>,
    pub events: HashMap<String, String>,
    /// Each event's plane (`block`, `player/session`): where its record is.
    pub planes: HashMap<String, &'static str>,
}

/// The whole surface: groups by dotted name, data types by name.
#[derive(Default)]
pub(crate) struct Surface {
    pub groups: HashMap<String, Group>,
    pub structs: HashMap<String, StructShape>,
    pub enums: HashMap<String, EnumShape>,
    /// An event's arguments' type (`Block.BreakArgs`): its plane and name.
    pub args_planes: HashMap<String, (&'static str, &'static str)>,
}

/// What separates a domain's segments (`client/control`), and the groups'
/// in a source (`Client.Control`).
const DOMAIN_SEP: char = '/';
const GROUP_SEP: &str = yog_script_ids::system::NAMESPACE_SEP;
const ARGS: &str = yog_script_ids::system::ARGS_SUFFIX;

/// Yog's surface, made once a process.
pub(crate) static SURFACE: LazyLock<Surface> = LazyLock::new(Surface::make);

pub(super) fn requires_to_server(methods: &[YogMethod]) -> bool {
    methods
        .iter()
        .any(|method| method.address == yog_ids::service_net::SEND_TO_SERVER)
}

mod completion;

// DataValue is an owned, recursive SDK value. Until both script backends can
// lower its ownership and constructors, do not advertise it as an unknown type.
fn contains_unlowered_data(shape: &Shape) -> bool {
    match shape {
        Shape::Named(named) => named.name() == yog_ids::typed::DATA_VALUE,
        Shape::Struct(record) => record
            .fields
            .iter()
            .any(|field| contains_unlowered_data(&(field.shape)())),
        Shape::List(inner) | Shape::Map(inner) | Shape::Optional(inner) => {
            contains_unlowered_data(&inner())
        }
        _ => false,
    }
}

impl Surface {
    fn make() -> Self {
        let mut out = Surface::default();
        for s in yog_event::services() {
            let Shape::Struct(request) = &s.shape else {
                continue;
            };
            if contains_unlowered_data(&s.shape) || contains_unlowered_data(&s.reply) {
                continue;
            }
            let subject = request.fields.first().and_then(|f| {
                yog_event::SUBJECTS
                    .iter()
                    .find(|(field, _)| *field == f.name)
            });
            let (group, params) = match subject {
                Some((_, handle)) => (handle.to_string(), request.fields[1..].to_vec()),
                None => (group_name(s.domain), request.fields.clone()),
            };
            for f in &params {
                out.note(&(f.shape)());
            }
            out.note(&s.reply);
            // The namespace segments above a leaf group are also
            // members: Client must exist even if all its services are
            // actually in Client.Control and another subgroup.
            let mut parent = group.as_str();
            while let Some((prefix, _)) = parent.rsplit_once(GROUP_SEP) {
                out.groups.entry(prefix.to_owned()).or_default();
                parent = prefix;
            }
            let method = YogMethod {
                params,
                reply: s.reply.clone(),
                domain: s.domain,
                address: s.address,
                on_handle: subject.is_some(),
            };
            out.groups
                .entry(group)
                .or_default()
                .methods
                .entry(s.name.to_string())
                .or_default()
                .push(method);
        }
        for e in yog_event::all() {
            out.event(&e);
        }
        out
    }

    /// Event `e` as its plane's first group's (`player/session` `Join` is
    /// `Player.Join`), its arguments a type of that group.
    fn event(&mut self, e: &yog_event::EventInfo) {
        let Shape::Struct(args) = &e.shape else {
            return;
        };
        let plane = e.plane.split(DOMAIN_SEP).next().unwrap_or(e.plane);
        let group = yog_codegen::pascal(plane);
        let args_name = subgroup(&group, &format!("{}{ARGS}", e.name));
        for f in &args.fields {
            self.note(&(f.shape)());
        }
        self.structs.insert(args_name.clone(), args.clone());
        self.args_planes
            .insert(args_name.clone(), (e.plane, e.name));
        let g = self.groups.entry(group).or_default();
        g.events.insert(e.name.to_string(), args_name);
        g.planes.insert(e.name.to_string(), e.plane);
    }

    /// The structs and enums `shape` names (and theirs), by name.
    fn note(&mut self, shape: &Shape) {
        match shape {
            Shape::Struct(s) if !self.structs.contains_key(s.name) => {
                self.structs.insert(s.name.to_string(), s.clone());
                for f in &s.fields {
                    self.note(&(f.shape)());
                }
            }
            Shape::Enum(e) if !self.enums.contains_key(e.name) => {
                self.enums.insert(e.name.to_string(), e.clone());
            }
            Shape::List(inner) | Shape::Map(inner) | Shape::Optional(inner) => self.note(&inner()),
            _ => {}
        }
    }

    /// Whether `name` is a group, a struct or an enum of the surface.
    pub fn knows(&self, name: &str) -> bool {
        self.groups.contains_key(name)
            || self.structs.contains_key(name)
            || self.enums.contains_key(name)
    }
}

/// `client/control` → `Client.Control`.
fn group_name(domain: &str) -> String {
    domain
        .split(DOMAIN_SEP)
        .map(yog_codegen::pascal)
        .collect::<Vec<_>>()
        .join(GROUP_SEP)
}

/// The group a member `name` of group `group` is (`Client` + `Control`).
pub(crate) fn subgroup(group: &str, name: &str) -> String {
    format!("{group}{GROUP_SEP}{name}")
}

#[cfg(test)]
mod tests;
