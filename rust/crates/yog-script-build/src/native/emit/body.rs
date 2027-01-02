//! Lower checked statements while preserving owned array moves and borrowed places.
use super::{Result, Scope, binary, expression, ident, local_scalar, nullable, ty};
use yog_script_analyze::{
    Type, Types,
    ast::{Binding, Block, Expr, ExprKind, Stmt},
};

pub(in crate::native) struct Body<'a> {
    types: &'a Types,
    scope: Scope<'a>,
    result: &'a str,
    pub code: String,
    loops: Vec<bool>,
}

impl<'a> Body<'a> {
    pub fn new(types: &'a Types, scope: &Scope<'a>, result: &'a str) -> Self {
        let mut scope = scope.clone();
        scope.numerical_types = Some(types);
        Self {
            types,
            scope,
            result,
            code: String::new(),
            loops: Vec::new(),
        }
    }

    fn emit(&self, e: &Expr) -> Result<String> {
        expression(e, self.types, &self.scope)
    }

    pub fn return_expr(&mut self, e: &Expr) -> Result<()> {
        crate::native::source_map::mark(&mut self.code, e.span);
        if self.result == "()" && self.types.of(e) == Some(&Type::Void) {
            self.code.push_str(&format!("{};\n", self.emit(e)?));
            return Ok(());
        }
        self.return_value(e)
    }

    fn return_value(&mut self, e: &Expr) -> Result<()> {
        if self.result == "Option<String>" {
            let code = nullable::owned_text_return(e, self.types, &self.scope)?;
            self.code.push_str(&format!("return {code};\n"));
            return Ok(());
        }
        if let Some(inner) = self
            .result
            .strip_prefix("Option<")
            .and_then(|ty| ty.strip_suffix('>'))
        {
            let code = nullable::copy_value(e, inner, self.types, &self.scope)?;
            self.code.push_str(&format!("return {code};\n"));
            return Ok(());
        }
        if self.scope.owner.is_some()
            && self.result.starts_with("Vec<")
            && !(matches!(e.kind, ExprKind::NewArray { .. })
                || matches!(e.kind, ExprKind::Ident(_))
                    && self.types.is_local(e)
                    && !self.scope.borrowed_parameter(e, self.types)
                || self.scope.detached_array_call(e, self.types)
                || super::callbacks::detached_array(e, self.types, &self.scope)
                || super::collections::detached_array(e, self.types, &self.scope)
                || super::linq::detached_array(e, self.types, &self.scope))
        {
            return Err("native owned array result must be a fresh array, owned local or detached owned method result".into());
        }
        if self.scope.checked_type(ty(self.types, e)?)? != self.result {
            return Err("native return requires an exact result type".into());
        }
        self.code.push_str(&format!("return {};\n", self.emit(e)?));
        Ok(())
    }

    pub fn block(&mut self, block: &Block) -> Result<()> {
        let bindings = self.scope.nullable_values.clone();
        let result = block
            .stmts
            .iter()
            .try_for_each(|statement| self.statement(statement));
        self.scope.nullable_values = bindings;
        result
    }

    fn enclosed(&mut self, statement: &Stmt) -> Result<()> {
        self.code.push_str("{\n");
        if let Stmt::Block(block) = statement {
            self.block(block)?;
        } else {
            let bindings = self.scope.nullable_values.clone();
            let result = self.statement(statement);
            self.scope.nullable_values = bindings;
            result?;
        }
        self.code.push_str("}\n");
        Ok(())
    }

    fn foreach(
        &mut self,
        declared: Option<&yog_script_analyze::ast::Type>,
        name: &yog_script_analyze::ast::Name,
        iter: &Expr,
        body: &Stmt,
    ) -> Result<()> {
        // A borrowed contiguous sequence cannot escape or be mutated;
        // scalar/Copy records are copied; inline class instances are lent in place.
        // An immutable receiver may lend its own contiguous field just
        // like an explicit in-parameter. Never copy or move the field.
        let owned_field = self.scope.readonly_receiver
            && self.scope.instance_field(iter, self.types).is_some()
            && matches!(
                self.scope.collections.checked(ty(self.types, iter)?),
                Some((yog_script_analyze::CollectionKind::List, _))
            );
        let sdk_list = super::sdk_record::list_binding(iter, self.types, &self.scope);
        if (!self.scope.borrowed_parameter(iter, self.types)
            && !sdk_list
            && !owned_field
            && !self.scope.readonly_collection_property(iter, self.types))
            || self.scope.mutable_borrowed_parameter(iter, self.types)
            || self.types.conversion(iter).is_some()
            || self.types.recast(iter).is_some()
            || self.types.operator(iter).is_some()
        {
            return Err("native foreach requires a borrowed contiguous sequence".into());
        }
        let item = match ty(self.types, iter)? {
            Type::Array(item, 1) => item.as_ref(),
            other => self
                .scope
                .collections
                .checked(other)
                .map(|(_, item)| item)
                .ok_or("native foreach requires a contiguous collection")?,
        };
        // Bytes have scalar value semantics in a flat array, not the
        // provider ABI or the generic collection specialization.
        if self.types.item(iter) != Some(item) {
            return Err("native foreach requires the exact checked element type".into());
        }
        // Sealed inline objects keep their original identity. Unlike a
        // Copy value record, the iteration binding is a readonly loan.
        let class = self.scope.class_name(item);
        let sdk_record = sdk_list && super::sdk_record::shape(item).is_some();
        let text = item == &Type::String;
        let item = if sdk_record {
            super::sdk_record::shape(item)
                .ok_or("native SDK list requires a checked record element")?
                .name
                .to_owned()
        } else if text {
            "::std::string::String".to_owned()
        } else if let Some(class) = class {
            format!("Ys{class}")
        } else if matches!(ty(self.types, iter)?, Type::Array(_, 1))
            && self.scope.record_name(item).is_none()
        {
            local_scalar(item)?.to_owned()
        } else {
            self.scope.collection_item(item)?
        };
        if let Some(declared) = declared {
            let layout = if text {
                super::collections::written_owned_value_layout(declared)
                    .ok_or("native text list element type mismatch")?
            } else if sdk_record {
                self.types
                    .written_yog(declared)
                    .ok_or("native SDK list element type mismatch")?
                    .to_owned()
            } else {
                self.scope
                    .sealed_class_decl(declared)
                    .map(|name| format!("Ys{name}"))
                    .map_or_else(|| self.scope.decl_type(declared), Ok)?
            };
            if layout != item {
                return Err("native foreach requires the exact element type".into());
            }
        }
        let depth = self.loops.len();
        let pattern = if class.is_some() || sdk_record || text {
            ""
        } else {
            "&"
        };
        let view = if text {
            ".map(::std::string::String::as_str)"
        } else {
            ""
        };
        self.code.push_str(&format!(
            "'ys_loop_{depth}: for {pattern}{} in ({}).iter(){view} ",
            ident("v", &name.text)?,
            if owned_field {
                super::collections::contiguous_slice(
                    iter,
                    self.types
                        .item(iter)
                        .ok_or("native foreach needs a checked item")?,
                    self.types,
                    &self.scope,
                )?
            } else {
                self.emit(iter)?
            }
        ));
        self.loops.push(false);
        // The loop item may shadow an outer nullable value, but the
        // iterator expression above still sees the outer binding.
        let bindings = self.scope.nullable_values.clone();
        self.scope.nullable_values.remove(&name.text);
        let binding = Types::binding_id(name);
        if class.is_some() {
            self.scope.borrowed_parameters.insert(binding);
        }
        if sdk_record {
            self.scope.sdk_record_loans.insert(binding);
        }
        if text {
            self.scope.borrowed_text.insert(binding);
        }
        let result = self.enclosed(body);
        if text {
            self.scope.borrowed_text.remove(&binding);
        }
        if sdk_record {
            self.scope.sdk_record_loans.remove(&binding);
        }
        if class.is_some() {
            self.scope.borrowed_parameters.remove(&binding);
        }
        self.scope.nullable_values = bindings;
        self.loops.pop();
        result
    }

    /// A local owned or borrowed receiver cannot be rebound during the RHS.
    /// Evaluate its index once before the RHS, reading the previous element
    /// before the RHS for compound assignment, just as on the JVM.
    fn index_assignment(
        &mut self,
        receiver: &Expr,
        indexes: &[Expr],
        op: Option<&yog_script_analyze::ast::BinOp>,
        value: &Expr,
        element: &Type,
    ) -> Result<()> {
        let [index] = indexes else {
            return Err("native indexed write requires one index".into());
        };
        if super::collections::owned_value_layout(element).is_some()
            || crate::native::verified_import::owned_list_item(element, &self.scope).is_some()
        {
            return Err(
                "native owned value list replacement requires a checked ownership policy".into(),
            );
        }
        if ty(self.types, index)? != &Type::I32 {
            return Err("native indexed write requires an i32 index".into());
        }
        let receiver = self.emit(receiver)?;
        let index = self.emit(index)?;
        let rhs = self.emit(value)?;
        self.code
            .push_str(&format!("{{ let index = ({index}) as usize; "));
        if let Some(op) = op {
            self.code
                .push_str(&format!("let prior = {receiver}[index]; let rhs = {rhs}; "));
            let result = binary(*op, element, "prior", "rhs")?;
            self.code
                .push_str(&format!("{receiver}[index] = {result}; }}\n"));
        } else {
            self.code
                .push_str(&format!("let rhs = {rhs}; {receiver}[index] = rhs; }}\n"));
        }
        Ok(())
    }

    fn statement(&mut self, statement: &Stmt) -> Result<()> {
        // The for-loop's condition is emitted after its own initializer.
        // Blocks have no executable source anchor of their own.
        let span = match statement {
            Stmt::Local {
                binding: Binding::One(name),
                ..
            } => Some(name.span),
            Stmt::Assign { place, .. } => Some(place.span),
            Stmt::If { cond, .. } | Stmt::While { cond, .. } => Some(cond.span),
            Stmt::Foreach { iter, .. } => Some(iter.span),
            Stmt::Break(span) | Stmt::Continue(span) | Stmt::Return(_, span) => Some(*span),
            Stmt::Expr(expr) => Some(expr.span),
            _ => None,
        };
        if let Some(span) = span {
            crate::native::source_map::mark(&mut self.code, span);
        }
        match statement {
            Stmt::Local {
                ty: declared,
                binding: Binding::One(name),
                value: Some(value),
                mutable,
            } => {
                let binding = Types::binding_id(name);
                if let Some(class) = self
                    .scope
                    .classes
                    .and_then(|classes| classes.local_owners)
                    .and_then(|owners| owners.bindings.get(&binding))
                {
                    if !matches!(value.kind, ExprKind::New { .. })
                        || self.scope.class_name(ty(self.types, value)?) != Some(class.as_str())
                        || declared.as_ref().is_some_and(|t| {
                            self.scope.sealed_class_decl(t) != Some(class.as_str())
                        })
                    {
                        return Err(
                            "native authored owner requires exact fresh concrete construction"
                                .into(),
                        );
                    }
                    self.scope.require_sdk_dependency()?;
                    let code = self.emit(value)?;
                    self.code.push_str(&format!(
                        "let {} = __yog_authored_owners::__yog_own_{class}({code});\n",
                        ident("v", &name.text)?
                    ));
                    self.scope.promoted_classes.insert(binding, *mutable);
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                let transfer = match &value.kind {
                    ExprKind::Move(source) if self.scope.owned_object(source, self.types) => {
                        Some(source.as_ref())
                    }
                    _ => None,
                };
                if transfer.is_some()
                    || super::super::verified_import::is_factory_result(
                        value,
                        self.types,
                        &self.scope,
                    )
                {
                    if declared.is_some() {
                        return Err("native object reference requires an inferred binding".into());
                    }
                    // Transfer the instance reference, never clone it implicitly.
                    let source = transfer.unwrap_or(value);
                    let optional = match self.types.of(source) {
                        Some(Type::Nullable(item)) => Some(item.as_ref().clone()),
                        _ => None,
                    };
                    let code = if transfer.is_some()
                        && nullable::binding(source, self.types, &self.scope).is_some()
                    {
                        if optional.is_none() {
                            return Err(
                                "native move requires the entire nullable object owner".into()
                            );
                        }
                        nullable::lookup(source, self.types, &self.scope)?
                    } else {
                        self.emit(source)?
                    };
                    let keyword = if *mutable { "mut " } else { "" };
                    self.code.push_str(&format!(
                        "#[allow(unused_mut)] let {keyword}{} = {code};\n",
                        ident("v", &name.text)?
                    ));
                    let binding = Types::binding_id(name);
                    self.scope.owned_object_locals.insert(binding, *mutable);
                    self.scope.nullable_values.remove(&name.text);
                    if let Some(item) = optional {
                        self.scope
                            .nullable_values
                            .insert(name.text.clone(), (binding, item));
                    }
                    return Ok(());
                }
                if self.scope.owned_object(value, self.types) {
                    return Err("native object owner transfer requires explicit move".into());
                }
                if let Some(code) = crate::native::rust_import::result::local(
                    declared.as_ref(),
                    value,
                    *mutable,
                    self.types,
                    &self.scope,
                ) {
                    self.code
                        .push_str(&format!("let {} = {};\n", ident("v", &name.text)?, code?));
                    self.scope
                        .import_result_locals
                        .insert(Types::binding_id(name));
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if self.types.of(value) == Some(&Type::String) {
                    if declared
                        .as_ref()
                        .is_some_and(|ty| !super::text::written_string(ty))
                    {
                        return Err("native borrowed string local requires its exact type".into());
                    }
                    if let Some(owned) = super::text::concatenate(value, self.types, &self.scope) {
                        let keyword = if *mutable { "mut " } else { "" };
                        self.code.push_str(&format!(
                            "let {keyword}{}: String = {};\n",
                            ident("v", &name.text)?,
                            owned?
                        ));
                        self.scope.owned_text.insert(Types::binding_id(name));
                        self.scope.nullable_values.remove(&name.text);
                        return Ok(());
                    }
                    let value = self.emit(value)?;
                    let keyword = if *mutable { "mut " } else { "" };
                    self.code.push_str(&format!(
                        "let {keyword}{}: &str = {value};\n",
                        ident("v", &name.text)?
                    ));
                    self.scope
                        .borrowed_text
                        .insert(yog_script_analyze::Types::binding_id(name));
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if let Some(code) = crate::native::di::local(statement, self.types, &self.scope)? {
                    self.code.push_str(&code);
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if let Some((item, code)) =
                    nullable::local(declared.as_ref(), value, *mutable, self.types, &self.scope)?
                {
                    self.code
                        .push_str(&format!("let {} = {code};\n", ident("v", &name.text)?));
                    let binding = yog_script_analyze::Types::binding_id(name);
                    if item == Type::String
                        && nullable::owned_text(value, self.types, &self.scope).is_some()
                    {
                        self.scope.owned_nullable_text.insert(binding);
                    }
                    self.scope
                        .nullable_values
                        .insert(name.text.clone(), (binding, item));
                    return Ok(());
                }
                if let Some(code) = super::sdk_data::local(
                    declared.as_ref(),
                    value,
                    *mutable,
                    self.types,
                    &self.scope,
                ) {
                    self.code
                        .push_str(&format!("let {} = {};\n", ident("v", &name.text)?, code?));
                    self.scope.sdk_data_locals.insert(Types::binding_id(name));
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if let Some(code) = super::sdk_service::handle_local(
                    declared.as_ref(),
                    value,
                    *mutable,
                    self.types,
                    &self.scope,
                ) {
                    self.code.push_str(&format!(
                        "let {}: String = {};\n",
                        ident("v", &name.text)?,
                        code?
                    ));
                    self.scope.sdk_handle_locals.insert(Types::binding_id(name));
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if let Some(code) = super::sdk_record::list_local(
                    declared.as_ref(),
                    value,
                    *mutable,
                    self.types,
                    &self.scope,
                ) {
                    self.code
                        .push_str(&format!("let {} = {};\n", ident("v", &name.text)?, code?));
                    let binding = Types::binding_id(name);
                    self.scope.sdk_list_locals.insert(binding);
                    self.scope.borrowed_parameters.insert(binding);
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if let Some(code) = crate::native::verified_import::compound_local(
                    declared.as_ref(),
                    value,
                    *mutable,
                    self.types,
                    &self.scope,
                ) {
                    self.code
                        .push_str(&format!("let {} = {};\n", ident("v", &name.text)?, code?));
                    self.scope
                        .verified_compound_locals
                        .insert(Types::binding_id(name));
                    if crate::native::verified_import::owns_enum_expression(
                        value,
                        self.types,
                        &self.scope,
                    ) {
                        self.scope
                            .owned_verified_enum_locals
                            .insert(Types::binding_id(name));
                    }
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if let Some(code) = crate::native::verified_import::constructed_local(
                    declared.as_ref(),
                    value,
                    *mutable,
                    self.types,
                    &self.scope,
                ) {
                    self.code
                        .push_str(&format!("let {} = {};\n", ident("v", &name.text)?, code?));
                    self.scope
                        .verified_record_locals
                        .insert(Types::binding_id(name));
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if let Some(code) = self.scope.borrowed_row_local(
                    name,
                    declared.as_ref(),
                    value,
                    *mutable,
                    self.types,
                )? {
                    self.code.push_str(&code);
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                // A local may name one indexed readonly class element without
                // becoming another owner. Reuse the checked binding identity
                // used by foreach and in parameters. Plain local-to-local
                // object copies remain disallowed by the language.
                if self
                    .scope
                    .borrowed_class_element(value, self.types)
                    .is_some()
                    && let Some(class) = self.scope.borrowed_class(value, self.types)
                {
                    if *mutable
                        || self.types.conversion(value).is_some()
                        || self.types.recast(value).is_some()
                        || self.types.operator(value).is_some()
                        || declared
                            .as_ref()
                            .is_some_and(|ty| self.scope.sealed_class_decl(ty) != Some(class))
                    {
                        return Err("native class loan requires an immutable exact local".into());
                    }
                    self.code.push_str(&format!(
                        "let {}: &Ys{class} = {};\n",
                        ident("v", &name.text)?,
                        self.emit(value)?
                    ));
                    self.scope
                        .borrowed_parameters
                        .insert(Types::binding_id(name));
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                let t = ty(self.types, value)?;
                if let Some(layout) = super::sdk_value::layout(t) {
                    if declared.as_ref().is_some_and(|ty| {
                        super::sdk_value::declared(ty, self.types) != Some(layout)
                    }) {
                        return Err("native SDK value locals require exact storage".into());
                    }
                    self.scope.require_sdk_dependency()?;
                    let value = self.emit(value)?;
                    let qualifier = if *mutable {
                        self.scope
                            .mutable_sdk_value_locals
                            .insert(Types::binding_id(name));
                        "mut "
                    } else {
                        ""
                    };
                    self.code.push_str(&format!(
                        "let {qualifier}{} = {value};\n",
                        ident("v", &name.text)?
                    ));
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if let Some(layout) = super::vector::layout(t, self.types) {
                    if declared
                        .as_ref()
                        .is_some_and(|ty| super::vector::declared(ty, self.types) != Some(layout))
                    {
                        return Err("native numerical vector locals require exact storage".into());
                    }
                    let value = self.emit(value)?;
                    let binding = Types::binding_id(name);
                    let qualifier = if *mutable { "mut " } else { "" };
                    self.code.push_str(&format!(
                        "let {qualifier}{} = {value};\n",
                        ident("v", &name.text)?
                    ));
                    self.scope.vector_locals.insert(binding);
                    if *mutable {
                        self.scope.mutable_vector_locals.insert(binding);
                    }
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                if matches!(t, Type::Array(_, 1))
                    && !matches!(value.kind, ExprKind::NewArray { .. })
                    && !self.scope.detached_array_call(value, self.types)
                    && !super::callbacks::detached_array(value, self.types, &self.scope)
                    && !super::collections::detached_array(value, self.types, &self.scope)
                    && !super::linq::detached_array(value, self.types, &self.scope)
                {
                    return Err("aliased local arrays are not supported by native lowering".into());
                }
                if self.scope.class_name(t).is_some() && !matches!(value.kind, ExprKind::New { .. })
                {
                    return Err("native owned class local requires fresh construction".into());
                }
                if self.scope.collections.dictionary(t).is_some() {
                    let code = super::dictionary::local(
                        name,
                        declared.as_ref(),
                        value,
                        self.types,
                        &self.scope,
                    )?;
                    self.code.push_str(&code);
                    self.scope.nullable_values.remove(&name.text);
                    return Ok(());
                }
                let collection = self.scope.collections.checked(t);
                if collection.is_some()
                    && !matches!(value.kind, ExprKind::New { .. })
                    && !self.types.ownership_exchange(value)
                {
                    return Err("native list locals require fresh construction".into());
                }
                if *mutable && self.scope.struct_name(t).is_some() {
                    self.scope
                        .mutable_struct_locals
                        .insert(Types::binding_id(name));
                }
                let keyword = if *mutable || matches!(t, Type::Array(_, 1)) || collection.is_some()
                {
                    "mut "
                } else {
                    ""
                };
                let declared = declared
                    .as_ref()
                    .map(|t| {
                        if let Some(class) = self.scope.sealed_class_decl(t) {
                            Ok(format!("Ys{class}"))
                        } else {
                            self.scope.decl_type(t)
                        }
                    })
                    .transpose()?;
                let value_type = if let Some(class) = self.scope.class_name(t) {
                    format!("Ys{class}")
                } else {
                    self.scope.checked_type(t)?
                };
                if declared.as_deref().is_some_and(|ty| ty != value_type) {
                    return Err("native local initialization requires an exact type".into());
                }
                let annotation = declared.map(|t| format!(": {t}")).unwrap_or_default();
                self.code.push_str(&format!(
                    "let {keyword}{}{annotation} = {};\n",
                    ident("v", &name.text)?,
                    self.emit(value)?
                ));
                self.scope.nullable_values.remove(&name.text);
            }
            Stmt::Assign { place, op, value } => {
                if let Some((binding, _)) = self.scope.native_event_parameter
                    && (self.types.local_binding(place) == Some(binding)
                        || matches!(&place.kind, ExprKind::Member { expr, .. } if self.types.local_binding(expr) == Some(binding)))
                {
                    return Err("native event payload is readonly".into());
                }
                if self.types.of(place) == Some(&Type::String) {
                    if op.is_some()
                        || self.types.of(value) != Some(&Type::String)
                        || !self
                            .types
                            .local_binding(place)
                            .is_some_and(|binding| self.scope.borrowed_text.contains(&binding))
                    {
                        return Err("native string assignment requires a local borrowed value, not owned storage".into());
                    }
                    if super::text::concatenate(value, self.types, &self.scope).is_some() {
                        return Err(
                            "native borrowed string assignment cannot retain temporary text".into(),
                        );
                    }
                    let dest = self.emit(place)?;
                    let value = self.emit(value)?;
                    self.code.push_str(&format!("{dest} = {value};\n"));
                    return Ok(());
                }
                if let Some(result) =
                    super::slots::assign(place, op.as_ref(), value, self.types, &self.scope)
                {
                    self.code.push_str(&result?);
                    return Ok(());
                }
                if let Some(result) =
                    nullable::assign_field(place, op.as_ref(), value, self.types, &self.scope)
                {
                    self.code.push_str(&result?);
                    return Ok(());
                }
                if nullable::binding(place, self.types, &self.scope).is_some() {
                    return Err("native nullable value locals are immutable".into());
                }
                if crate::native::di::shared_place(place, self.types, &self.scope) {
                    return Err("native Shared service is readonly".into());
                }
                if let Some(result) =
                    super::dictionary::assign(place, op.as_ref(), value, self.types, &self.scope)
                {
                    self.code.push_str(&result?);
                    return Ok(());
                }

                if self.scope.readonly_receiver && self.scope.instance_place(place, self.types) {
                    return Err("native readonly receiver cannot be mutated".into());
                }
                if self.scope.borrowed_write_forbidden(place, self.types) {
                    return Err(
                        "native borrowed arrays cannot be replaced or readonly elements mutated"
                            .into(),
                    );
                }
                if let ExprKind::Index { expr, .. } = &place.kind
                    && matches!(
                        self.scope.collections.checked(ty(self.types, expr)?),
                        Some((yog_script_analyze::CollectionKind::List, _))
                    )
                    && !super::collections::mutable_list_place(expr, self.types, &self.scope)
                {
                    return Err("native list index mutation requires an owned mutable place".into());
                }
                // Whole inline elements can be replaced in checked local
                // storage. A member/receiver of an indexed value remains a
                // detached read, and is not opened as a mutable loan.
                let indexed_local = match &place.kind {
                    ExprKind::Index {
                        expr,
                        args,
                        safe: false,
                    } if matches!(expr.kind, ExprKind::Ident(_))
                        && self.types.is_local(expr)
                        && (matches!(ty(self.types, expr)?, Type::Array(_, 1))
                            || matches!(
                                self.scope.collections.checked(ty(self.types, expr)?),
                                Some((yog_script_analyze::CollectionKind::List, _))
                            )) =>
                    {
                        Some((expr, args))
                    }
                    _ => None,
                };
                if indexed_local.is_none()
                    && self.scope.struct_place(place, self.types) == Some(false)
                {
                    return Err("native struct mutation requires a checked mutable local".into());
                }
                let t = ty(self.types, place)?;
                let shift_count = matches!(
                    op,
                    Some(yog_script_analyze::ast::BinOp::Shl | yog_script_analyze::ast::BinOp::Shr)
                ) && matches!(t, Type::I32 | Type::I64)
                    && ty(self.types, value)? == &Type::I32;
                if (ty(self.types, value)? != t && !shift_count)
                    || self.types.assigned(place).is_some()
                {
                    return Err(
                        "native assignment requires a scalar without implicit conversion".into(),
                    );
                }
                if self.scope.class_name(t).is_some() {
                    let field = self
                        .scope
                        .instance_field(place, self.types)
                        .ok_or("native owned class replacement requires an instance field")?;
                    if op.is_some() || self.scope.readonly_fields.contains(field) {
                        return Err(
                            "native owned class replacement requires a mutable field".into()
                        );
                    }
                    let source = match &value.kind {
                        ExprKind::New { .. } => value,
                        ExprKind::Move(source) if self.scope.owned_local(source, self.types) => source.as_ref(),
                        _ => return Err("native owned class replacement requires fresh construction or explicit owned local move".into()),
                    };
                    self.code.push_str(&format!(
                        "{} = {};\n",
                        self.emit(place)?,
                        self.emit(source)?
                    ));
                    return Ok(());
                }
                if matches!(t, Type::Array(_, 1)) {
                    let ExprKind::Move(source) = &value.kind else {
                        return Err("owned native array replacement requires move".into());
                    };
                    if op.is_some()
                        || self.scope.instance_field(place, self.types).is_none()
                        || !matches!(source.kind, ExprKind::Ident(_))
                        || !self.types.is_local(source)
                        || self.scope.borrowed_parameter(source, self.types)
                    {
                        return Err(
                            "native array move requires an owned field and local source".into()
                        );
                    }
                    self.code.push_str(&format!(
                        "{} = {};\n",
                        self.emit(place)?,
                        self.emit(source)?
                    ));
                    return Ok(());
                }
                let vector_replacement = super::vector::layout(t, self.types).is_some()
                    && (matches!(place.kind, ExprKind::Index { .. })
                        || self.types.local_binding(place).is_some_and(|id| {
                            self.scope.mutable_vector_locals.contains(&id)
                                && matches!(place.kind, ExprKind::Ident(_))
                        })
                        || self
                            .scope
                            .instance_field(place, self.types)
                            .is_some_and(|field| !self.scope.readonly_fields.contains(field)));
                let sdk_value_replacement = super::sdk_value::layout(t).is_some()
                    && ((matches!(place.kind, ExprKind::Ident(_))
                        && self.types.local_binding(place).is_some_and(|binding| {
                            self.scope.mutable_sdk_value_locals.contains(&binding)
                        }))
                        || self
                            .scope
                            .instance_field(place, self.types)
                            .is_some_and(|field| !self.scope.readonly_fields.contains(field)));
                if let ExprKind::Member { expr, .. } = &place.kind
                    && self
                        .types
                        .of(expr)
                        .and_then(super::sdk_value::layout)
                        .is_some()
                {
                    return Err("native SDK value coordinates are readonly".into());
                }
                // Numerical SDK values are replaced as whole values, not opened
                // as writable coordinate references (their public fields are readonly).
                if let ExprKind::Member { expr, .. } = &place.kind
                    && self
                        .types
                        .of(expr)
                        .and_then(|ty| super::vector::layout(ty, self.types))
                        .is_some()
                {
                    return Err("native numerical vector coordinates are readonly".into());
                }
                if !(op.is_none()
                    && (vector_replacement
                        || sdk_value_replacement
                        || (self.scope.record_name(t).is_some()
                            && matches!(place.kind, ExprKind::Index { .. }))
                        || (self.scope.struct_name(t).is_some()
                            && (indexed_local.is_some()
                                || self.scope.struct_place(place, self.types) == Some(true)))))
                {
                    local_scalar(t)?;
                }
                if let Some((expr, args)) = indexed_local {
                    return self.index_assignment(expr, args, op.as_ref(), value, t);
                }
                let dest = self.emit(place)?;
                let value = self.emit(value)?;
                let rhs = if let Some(op) = op {
                    binary(*op, t, &dest, &value)?
                } else {
                    value
                };
                self.code.push_str(&format!("{dest} = {rhs};\n"));
            }
            Stmt::If {
                cond,
                then,
                otherwise,
            } => {
                self.code.push_str(&format!("if {} ", self.emit(cond)?));
                self.enclosed(then)?;
                if let Some(otherwise) = otherwise {
                    self.code.push_str("else ");
                    self.enclosed(otherwise)?;
                }
            }
            Stmt::Foreach {
                ty: declared,
                binding: Binding::One(name),
                iter,
                body,
                mutable: false,
                awaits: false,
            } => self.foreach(declared.as_ref(), name, iter, body)?,
            Stmt::While { cond, body } => {
                let depth = self.loops.len();
                self.code
                    .push_str(&format!("'ys_loop_{depth}: while {} ", self.emit(cond)?));
                self.loops.push(false);
                self.enclosed(body)?;
                self.loops.pop();
            }
            Stmt::For {
                init: Some(init),
                cond: Some(cond),
                step: Some(step),
                body,
            } => {
                self.code.push_str("{\n");
                let bindings = self.scope.nullable_values.clone();
                self.statement(init)?;
                let depth = self.loops.len();
                crate::native::source_map::mark(&mut self.code, cond.span);
                self.code.push_str(&format!(
                    "'ys_loop_{depth}: while {} {{\n",
                    self.emit(cond)?
                ));
                // Continue exits the labeled body, then executes the step
                // outside its locals; break exits the actual loop.
                self.code.push_str(&format!("'ys_step_{depth}: "));
                self.loops.push(true);
                self.enclosed(body)?;
                self.loops.pop();
                self.statement(step)?;
                self.scope.nullable_values = bindings;
                self.code.push_str("}\n}\n");
            }
            Stmt::Break(_) | Stmt::Continue(_) => {
                let depth = self
                    .loops
                    .len()
                    .checked_sub(1)
                    .ok_or("native loop control outside a loop")?;
                let command = match statement {
                    Stmt::Break(_) => format!("break 'ys_loop_{depth};"),
                    Stmt::Continue(_) if self.loops[depth] => format!("break 'ys_step_{depth};"),
                    _ => format!("continue 'ys_loop_{depth};"),
                };
                self.code.push_str(&command);
                self.code.push('\n');
            }
            Stmt::Block(block) => {
                self.code.push_str("{\n");
                self.block(block)?;
                self.code.push_str("}\n");
            }
            Stmt::Return(Some(e), _) => self.return_value(e)?,
            Stmt::Return(None, _) if self.result == "()" => self.code.push_str("return;\n"),
            Stmt::Expr(e)
                if self.scope.host_registry.is_some()
                    && matches!(e.kind, ExprKind::Call { .. })
                    && self.types.of(e) == Some(&Type::Void) =>
            {
                self.code.push_str(&format!("{};\n", self.emit(e)?));
            }
            Stmt::Expr(e) if self.types.ownership_exchange(e) => {
                self.code.push_str(&format!("drop({});\n", self.emit(e)?));
            }
            Stmt::Expr(e) if super::dictionary::is_call(e, self.types, &self.scope) => {
                self.code.push_str(&format!("{};\n", self.emit(e)?));
            }
            Stmt::Expr(e)
                if let ExprKind::Call { callee, args } = &e.kind
                    && let Some(result) =
                        super::callbacks::call(e, callee, args, self.types, &self.scope) =>
            {
                self.code.push_str(&format!("{};\n", result?));
            }
            Stmt::Expr(e)
                if let ExprKind::Call { callee, args } = &e.kind
                    && let Some(result) =
                        super::game_log::call(e, callee, args, self.types, &self.scope) =>
            {
                self.code.push_str(&format!("let _ = {};\n", result?));
            }
            Stmt::Expr(e)
                if let ExprKind::Call { callee, args } = &e.kind
                    && let Some(result) =
                        super::sdk_service::call(e, callee, args, self.types, &self.scope) =>
            {
                self.code.push_str(&format!("let _ = {};\n", result?));
            }
            // The authored call statement intentionally discards a checked
            // provider reply. Evaluate it exactly once; do not retain an
            // unused Result or turn an expected business error into a panic.
            Stmt::Expr(e)
                if crate::native::rust_import::result::direct(e, self.types, &self.scope)
                    || crate::native::rust_import::result::direct_optional(
                        e,
                        self.types,
                        &self.scope,
                    ) =>
            {
                let call = super::call_result_import(e, self.types, &self.scope)?;
                self.code.push_str(&format!("let _ = {call};\n"));
            }
            Stmt::Expr(e)
                if self.types.of(e) == Some(&Type::Void)
                    && let Some(result) =
                        crate::native::rust_import::result::method(e, self.types, &self.scope) =>
            {
                self.code.push_str(&format!("{};\n", result?));
            }
            // The authored service may invoke another selected stateless
            // module method as a statement, preserving effect order.
            Stmt::Expr(e) if super::stateless_mod_call(e, self.types, &self.scope) => {
                self.code.push_str(&format!("{};\n", self.emit(e)?));
            }
            // Borrowed and owned interface views use the same checked
            // declaring slot for effectful statements as for value calls.
            Stmt::Expr(e)
                if self.types.of(e) == Some(&Type::Void)
                    && let ExprKind::Call { callee, .. } = &e.kind
                    && let ExprKind::Member {
                        expr, safe: false, ..
                    } = &callee.kind
                    && (self.scope.borrowed_interface(expr, self.types).is_some()
                        || self.scope.owned_object(expr, self.types)) =>
            {
                self.code.push_str(&format!("{};\n", self.emit(e)?));
            }
            // A checked native instance call may execute as a void statement.
            Stmt::Expr(e)
                if (self.scope.instance_receiver
                    || super::array::is_call(e, self.types)
                    || super::collections::is_list_call(e, self.types, &self.scope)
                    || super::owned::is_owned_class_call(e, self.types, &self.scope)
                    || self.types.method(e).is_some_and(|method| {
                        crate::native::rust_import::is_call(method, &self.scope)
                            || method.owner.as_deref().is_some_and(|owner| {
                                self.scope.mutating_value_methods.contains_key(owner)
                                    || self.scope.value_static_methods.contains_key(owner)
                                    || self.scope.value_methods.contains_key(owner)
                            })
                            || self.scope.classes.is_some_and(|classes| {
                                method
                                    .owner
                                    .as_deref()
                                    .is_some_and(|owner| classes.local_bindings.contains(owner))
                            })
                    }))
                    && matches!(e.kind, ExprKind::Call { .. })
                    && self
                        .types
                        .method(e)
                        .is_some_and(|method| method.ret == Type::Void) =>
            {
                self.code.push_str(&format!("{};\n", self.emit(e)?));
            }
            _ => return Err("unsupported native statement".into()),
        }
        Ok(())
    }
}
