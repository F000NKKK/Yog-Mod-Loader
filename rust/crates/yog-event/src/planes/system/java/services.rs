//! `dev.yog.bus.YogServices`: each service's record, called on the bus.

use std::fmt::Write;

use yog_data::Shape;
use yog_data::schema::StructShape;

use crate::ServiceInfo;

use super::frames;
use super::types::{TYPES, boxed, java_type};
use super::{Entry, Out, SCRIPT_BYTES_CALL, field, file, key_param, listen_target, name, target};

/// The class it writes.
pub(super) const CLASS: &str = "YogServices";

/// Validate scalar request fields before taking a frame or resolving a provider.
/// Java's wider signed representation must not send numbers that a Rust
/// request of the same schema cannot construct.
fn guard(s: &ServiceInfo, otherwise: &str) -> String {
    let Shape::Struct(record) = &s.shape else {
        return String::new();
    };
    let mut invalid = Vec::new();
    for f in &record.fields {
        if let Some((min, max)) = crate::bounded_integer(&(f.shape)()) {
            let name = field(f.name);
            invalid.push(format!("this.{name} < {min}L || this.{name} > {max}L"));
        }
    }
    if invalid.is_empty() {
        return String::new();
    }
    format!(
        "        if ({}) return {otherwise};\n",
        invalid.join(" || ")
    )
}

/// Bridge the checked YS u8[] carrier (int[]) to the original packed
/// byte[] record. Evaluate arguments at the static call boundary and reject
/// invalid foreign Java inputs without contacting the provider.
fn script_bytes(s: &ServiceInfo, o: &mut Out, reply: &str) -> String {
    let Shape::Struct(record) = &s.shape else {
        return String::new();
    };
    if !record
        .fields
        .iter()
        .any(|f| matches!((f.shape)(), Shape::Bytes))
    {
        return String::new();
    }
    let mut params = Vec::new();
    let mut args = Vec::new();
    let mut convert = String::new();
    let missing = frames::missing(&s.reply);
    for f in &record.fields {
        let shape = (f.shape)();
        let name = field(f.name);
        if matches!(shape, Shape::Bytes) {
            let bytes = format!("packed_{name}");
            params.push(format!("int[] {name}"));
            args.push(bytes.clone());
            let _ = write!(
                convert,
                "        if ({name} == null) return {missing};\n        byte[] {bytes} = new byte[{name}.length];\n        for (int i = 0; i < {name}.length; i++) {{\n            int value = {name}[i];\n            if (value < 0 || value > 255) return {missing};\n            {bytes}[i] = (byte)value;\n        }}\n"
            );
        } else {
            params.push(format!("{} {name}", java_type(&shape, &mut o.records)));
            args.push(name);
        }
    }
    format!(
        "\n\n    public static {reply} {SCRIPT_BYTES_CALL}({}) {{\n{convert}        return new {}({}).call();\n    }}",
        params.join(", "),
        s.name,
        args.join(", ")
    )
}

/// A service's methods: `call` asks its provider and reads the reply — the
/// reply type's default when no one answers.
fn service_body(s: &ServiceInfo, o: &mut Out) -> String {
    let mut body = String::new();
    if s.key.is_none() {
        let _ = write!(
            body,
            "\n\n    private static final class Address {{\n        static final int AT = YogBus.resolve({});\n    }}",
            name(s.address)
        );
    }
    if let Some(host) = s.host {
        let _ = write!(
            body,
            "\n\n    /** The host's method answering it ({{@code NativeBridge}}), and where it's provided. */\n    public static final String HOST = \"{host}\";\n    public static final String ADDRESS = {};",
            name(s.address)
        );
    }
    let reply = java_type(&s.reply, &mut o.records);
    let _ = write!(
        body,
        "\n\n    public {reply} call() {{\n{}        YogMessage r = YogBus.call({}, packedFrame());\n        if (r.ok() && !r.isEmpty()) {{\n            try {{\n                YogFrame.Unpacker u = r.frame();\n                {reply} v = {};\n                u.finish();\n                return v;\n            }} catch (YogData.DecodeException e) {{\n                // Not a reply: as if no one answered.\n            }}\n        }}\n        return {};\n    }}",
        guard(s, &frames::missing(&s.reply)),
        target(s.address, s.key, "AT"),
        frames::unpack(&s.reply, 0),
        frames::missing(&s.reply)
    );
    body.push_str(&script_bytes(s, o, &reply));
    if let Shape::Struct(r) = &s.reply {
        let _ = write!(
            body,
            "\n\n    /** {{@link #call}}'s reply read where it is (valid until this thread's next bus call); null when no one answered. */\n    public {TYPES}.{n}.View callView() {{\n{}        YogMessage r = YogBus.call({}, packedFrame());\n        if (!r.ok() || r.isEmpty()) return null;\n        try {{\n            return new {TYPES}.{n}.View(r.frame());\n        }} catch (YogData.DecodeException e) {{\n            return null;\n        }}\n    }}",
            guard(s, "null"),
            target(s.address, s.key, "AT"),
            n = r.name
        );
    }
    let _ = write!(
        body,
        "\n\n    /** Answers it: the request in, the reply out; false if someone answers it already. */\n    public static boolean provide({}dev.yog.api.YogBus.Provider<{n}, {}> provider) {{\n        return YogBus.provide({}, (in, out) -> {{\n            {reply} v = provider.answer(fromFrame(in));\n            YogFrame.Packer p = out.frame();\n            {}\n            return YogBus.OK;\n        }});\n    }}",
        key_param(s.key),
        boxed(&reply),
        listen_target(s.address, s.key, "AT"),
        frames::pack(&s.reply, "v", 0),
        n = s.name
    );
    if s.host.is_some() {
        let _ = write!(
            body,
            "\n\n    /** The host method's result {{@code out}} (its \"none\" already null) packed as the reply. */\n    public static void reply(Object out, YogFrame.Packer p) {{\n        {reply} v = {};\n        {}\n    }}",
            frames::from_host(&s.reply, "out"),
            frames::pack(&s.reply, "v", 0)
        );
    }
    body
}

/// `dev.yog.bus.YogServices`.
pub(super) fn services(package: &str) -> (String, Vec<StructShape>) {
    let mut o = Out::default();
    let mut services = crate::services();
    // A domain's services together: one class each.
    services.sort_by_key(|s| s.domain);
    let entries: Vec<Entry> = services
        .into_iter()
        .map(|s| Entry {
            path: s.domain,
            name: s.name,
            body: service_body(&s, &mut o),
            shape: s.shape,
        })
        .collect();
    file(
        package,
        CLASS,
        "The bus's services: a record per call; {@code call} asks whoever provides it.",
        o,
        &entries,
    )
}
