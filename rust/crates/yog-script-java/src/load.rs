//! What a source does when the mods load, in its `$Load` — made then as a
//! mod is (`YsMod`), so a source without a `mod` does it too: its content's
//! objects bound to the content its files register (the generated Rust
//! does), its `[Provide("…")]` methods answering the bus (their request a
//! record of their parameters, as a `[Service]`'s).

use yog_script_analyze::ast::{Decl, Method};
use yog_script_ids::java::METHOD_REF;
use yog_script_ids::java::{
    CLASS, CLASS_LITERAL, FINAL, IMPLEMENTS, NEW, NULL, PRIVATE, PUBLIC, RECORD, RETURN, STATIC,
};
use yog_script_ids::jvm::{BUS_PROVIDE, EXPORT_RECORD, LOAD, OBJECTS_REGISTER, REQUEST};
use yog_script_ids::system::PROVIDE;

use crate::Gen;

impl Gen<'_> {
    /// Method `m` (Java's `name`), when it's `[Provide("…")]`: its request
    /// record written, its answering kept for `$Provided`.
    pub(crate) fn provided(&mut self, d: &Decl, m: &Method, name: &str) {
        let Some(address) = crate::index::attribute_text(d, PROVIDE) else {
            return;
        };
        if !self.statik {
            return self.not_yet("a `[Provide]` method that isn't `static`", m.name.span);
        }
        let request = format!("{}{REQUEST}", m.name.text);
        let fields = self.params(&m.params);
        self.code
            .line(format!("{PUBLIC} {RECORD} {request}({fields}) {{}}"));
        let layout = self.service_layout(m, &request);
        let owner = match &self.owner {
            Some((o, arity)) => self.index.place(o, *arity),
            None => self.class_name.clone(),
        };
        let q = self.temp();
        let args: Vec<String> = m
            .params
            .iter()
            .map(|p| format!("{q}.{}()", Self::ident(&p.name.text)))
            .collect();
        let call = format!("{owner}.{name}({})", args.join(", "));
        let answer = if m.ret.is_some() {
            format!("{q} -> {call}")
        } else {
            format!("{q} -> {{ {call}; {RETURN} {NULL}; }}")
        };
        let codec = layout.map_or_else(String::new, |(wire, reply)| {
            format!("{owner}.{wire}, {owner}.{reply}, ")
        });
        self.on_load.push(format!(
            "{BUS_PROVIDE}({}, {owner}.{request}{CLASS_LITERAL}, {codec}{answer});",
            self.code.str(&address)
        ));
    }

    /// Reuse the recursive typed native-import layouts for authored services.
    /// Keep the request and reply descriptors once per service.
    pub(crate) fn service_layout(
        &mut self,
        method: &Method,
        request: &str,
    ) -> Option<(String, String)> {
        let ret = method.ret.as_ref()?;
        let reply = self.export_type(ret, &mut Vec::new())?;
        let reply_type = if self.typed_reply(ret) {
            format!(
                "{}<{}>",
                yog_script_ids::jvm::EXPORT_DECODER,
                self.written(ret, true)
            )
        } else {
            yog_script_ids::jvm::EXPORT_TYPE.to_owned()
        };
        let fields = method
            .params
            .iter()
            .map(|p| self.export_type(&p.ty, &mut Vec::new()))
            .collect::<Option<Vec<_>>>()?;
        let wire = format!("{request}$Wire");
        let mut args = vec![format!("{request}{CLASS_LITERAL}")];
        args.extend(fields);
        self.code.line(format!(
            "{PRIVATE} {STATIC} {FINAL} {EXPORT_RECORD} {wire} = {NEW} {EXPORT_RECORD}({});",
            args.join(", ")
        ));
        let reply_field = format!("{request}$Reply");
        self.code.line(format!(
            "{PRIVATE} {STATIC} {FINAL} {reply_type} {reply_field} = {reply};"
        ));
        Some((wire, reply_field))
    }

    /// The file's `$Load`, when it has something to do when the mods load.
    pub(crate) fn load_class(&mut self) -> bool {
        if self.on_load.is_empty() {
            return false;
        }
        self.code.open(format!(
            "{PUBLIC} {STATIC} {FINAL} {CLASS} {LOAD} {IMPLEMENTS} {}",
            crate::MOD_INTERFACE
        ));
        self.code.open(format!("{PUBLIC} {LOAD}()"));
        for line in std::mem::take(&mut self.on_load) {
            self.code.line(line);
        }
        self.code.close("");
        self.code.close("");
        true
    }
}

impl Gen<'_> {
    /// Content `name` of kind `kind` with members: a class of its kind's
    /// object (`BlockObject`), its objects made by it for the content of
    /// its id (`Lamp`: `mymod:lamp`, its `lamp.yblock`'s).
    pub(crate) fn content_class(
        &mut self,
        d: &Decl,
        (kind, name): (&str, &str),
        header: &yog_script_analyze::ast::TypeHeader,
        body: &[Decl],
    ) {
        let Some(base) = yog_script_analyze::content_base(kind) else {
            return self.not_yet(
                "members of content of this kind",
                crate::decls::decl_span(d),
            );
        };
        let mut header = header.clone();
        header.bases.insert(0, written_named(base));
        // Its `saved` members: a block's are its chunk's, an entity's its
        // own store's, an item's its stack's (their objects' makers read
        // them in).
        if crate::saved::keeps_saved(body) {
            self.saved_owner = Some(name.to_string());
        }
        // Its `synced` members: a block's and an entity's objects send them
        // to the clients; an item's are its stack's data, which the game
        // sends (a client reads them by `ItemObject.Held`).
        if !crate::saved::synced_members(body).is_empty() {
            self.saved_owner = Some(name.to_string());
            self.on_stack = base == yog_script_ids::system::ITEM_OBJECT;
        }
        self.type_decl(d, (yog_script_ids::java::CLASS, name), &header, body);
        let Some(mod_id) = &self.mod_id else {
            return;
        };
        let id = yog_ids::qualify_in(mod_id, &yog_script_analyze::content_path(name));
        let line = format!(
            "{}.{OBJECTS_REGISTER}({}, {name}{METHOD_REF}{NEW});",
            self.index.place(base, 0),
            self.code.str(&id)
        );
        self.on_load.push(line);
    }
}

/// Type `name` as written (no arguments), where no source wrote it.
fn written_named(name: &str) -> yog_script_analyze::ast::Type {
    use yog_script_analyze::ast::{Name, Type, TypeKind};
    Type {
        kind: TypeKind::Path {
            path: vec![Name {
                text: name.to_string(),
                span: Default::default(),
            }],
            args: Vec::new(),
        },
        span: Default::default(),
    }
}
