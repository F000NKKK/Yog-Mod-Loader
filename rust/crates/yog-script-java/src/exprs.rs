//! Expressions: Java's own where they mean the same, the runtime's where
//! they don't (`==` on objects is `Objects.equals`, a list's element a
//! checked read, a struct copied where it's handed on).

use yog_script_analyze::Type;
use yog_script_analyze::ast::{BinOp, Expr, ExprKind, LambdaBody, Stmt, StrSeg, UnOp};

use yog_script_ids::java::{
    BOOLEAN, CHAR, DOUBLE, FALSE, FLOAT, INT, LONG, NULL, RETURN, ZERO, ZERO_CHAR,
};
use yog_script_ids::jvm::{
    COMPARE_UNSIGNED, COPY, DIVIDE_UNSIGNED, EQUALS, LONG_CLASS, OBJECT, OBJECTS, REF_VALUE,
    REMAINDER_UNSIGNED, REQUIRE_NON_NULL_ELSE, VALUE_STORAGE,
};
use yog_script_ids::members::TO_STRING;
use yog_script_ids::units::SECOND_SUFFIXES;

use super::Gen;
use crate::index::Kind;
use crate::types::{RUNTIME, primitive};
use yog_script_ids::java::UNSIGNED_SHR;

impl Gen<'_> {
    /// `e` as handed on: a struct's object copied, as Yog Script copies it.
    pub(crate) fn handed_expr(&mut self, e: &Expr) -> String {
        let v = self.expr(e);
        let ty = self.types.of(e);
        let value_type = ty.map(Type::non_null);
        let is_struct = matches!(value_type, Some(Type::Own(n, args)) if self.index.kind(&(n.clone(), args.len())) == Some(Kind::Struct))
            || Self::is_tuple(value_type);
        // These expressions may select existing storage rather than create a
        // new value. The transfer must detach it, even when it came through an
        // indexer, nullable unwrap, or a conditional.
        let existing = match &e.kind {
            ExprKind::This
            | ExprKind::Ident(_)
            | ExprKind::Member { .. }
            | ExprKind::Index { .. }
            | ExprKind::NotNull(_) => true,
            ExprKind::Conditional {
                then, otherwise, ..
            } => {
                // Async split_conditional already hands on each branch.
                self.machine.is_none()
                    || !(crate::machine::awaits(then) || crate::machine::awaits(otherwise))
            }
            ExprKind::Binary {
                op: BinOp::Coalesce,
                ..
            } => true,
            _ => false,
        };
        if !existing {
            return v;
        }
        // A generic method or collection sees a type parameter after JVM
        // erasure. Its actual argument may own value storage; references
        // and boxed primitives retain their identity through the same helper.
        if matches!(value_type, Some(Type::Param(_))) {
            return format!("{VALUE_STORAGE}.{COPY}({v})");
        }
        if !is_struct {
            return v;
        }
        if let Some(ty) = ty.filter(|t| t.is_nullable()) {
            // Preserve null and evaluate the source exactly once, in the
            // original argument/expression order.
            let ty = self.java(ty, true);
            let name = self.temp();
            self.code.line(format!("{ty} {name};"));
            format!("(({name} = {v}) == {NULL} ? {NULL} : {name}.{COPY}())")
        } else {
            format!("{v}.{COPY}()")
        }
    }

    /// `e` in Java: the operator its type declares when it's one, through
    /// the implicit conversion it goes through when it does.
    pub(crate) fn expr(&mut self, e: &Expr) -> String {
        if let Some(used) = self.types.operator(e).cloned() {
            return self.operator_call(e, &used);
        }
        let v = self.expr_kind(e);
        let v = match self.types.conversion(e).cloned() {
            Some(used) => self.converted(&used, &v),
            None => v,
        };
        // Gone where it's wanted by variance: Java's generics have none.
        match self.types.recast(e) {
            Some(to) => format!("(({}) ({OBJECT}) {v})", self.java(to, false)),
            None => v,
        }
    }

    /// An already checked local primitive array before its interface view.
    pub(crate) fn raw_linq_array(&mut self, e: &Expr) -> String {
        self.expr_kind(e)
    }

    fn expr_kind(&mut self, e: &Expr) -> String {
        if let Some(group) = self.group(e) {
            return group;
        }
        match &e.kind {
            ExprKind::Int(n) => self.number(&n.to_string(), e),
            ExprKind::Float(x) => self.number(&format!("{x:?}"), e),
            ExprKind::Unit { value, unit } => self.unit(value, unit, e),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Null => NULL.into(),
            ExprKind::Char(c) => java_char(*c, &self.code.str(&c.to_string())),
            ExprKind::RawStr(s) => self.code.str(s),
            ExprKind::Str(segs) => self.string(e, segs),
            ExprKind::Ident(name)
                if !self.types.is_local(e)
                    && let Some((_, qualified)) =
                        self.initializer_constants.iter().find(|(n, _)| n == name) =>
            {
                qualified.clone()
            }
            ExprKind::Ident(name) if let Some(field) = self.field_of(&self.read_key(e, name)) => {
                field.to_string()
            }
            ExprKind::Ident(name)
                if self
                    .types
                    .local_binding(e)
                    .is_some_and(|id| self.cells.contains(&id)) =>
            {
                format!("{}.{REF_VALUE}", Self::ident(&self.read_key(e, name)))
            }
            ExprKind::Ident(name) if let Some(read) = self.raw_read(e, &self.read_key(e, name)) => {
                read
            }
            // A generic type's static field: its arguments' set's.
            ExprKind::Ident(name)
                if !self.types.is_local(e)
                    && self
                        .owner
                        .as_ref()
                        .is_some_and(|o| self.index.static_per_type(o, name)) =>
            {
                self.own_static(name)
            }
            // A property of `this` by its name: its getter.
            ExprKind::Ident(name)
                if !self.types.is_local(e)
                    && self
                        .owner
                        .as_ref()
                        .is_some_and(|o| self.index.member_called(o, name)) =>
            {
                format!("{}()", Self::ident(name))
            }
            ExprKind::Ident(name) => Self::ident(&self.read_key(e, name)),
            ExprKind::This => self.this_ref(),
            ExprKind::Base => self.base_ref(),
            ExprKind::Member { expr, name, safe } => self.member(e, expr, &name.text, *safe),
            ExprKind::Call { callee, args } if let Some(m) = self.types.message(e).cloned() => {
                self.message_sent(e, (callee, args), &m)
            }
            ExprKind::Call { callee, args } => self.giving_back(e, |g| g.call(e, callee, args)),
            ExprKind::New { .. } => self.giving_back(e, |g| g.new_expr(e)),
            ExprKind::Unary { op, expr } => self.unary(*op, expr),
            ExprKind::Binary { op, left, right } => self.binary(e, *op, left, right),
            ExprKind::Conditional {
                cond,
                then,
                otherwise,
            } => {
                if let Some(v) = self.split_conditional(e, (cond, then, otherwise)) {
                    return v;
                }
                let c = self.expr(cond);
                if crate::switch::hoists(then) || crate::switch::hoists(otherwise) {
                    return self.branch_value(e, &c, |g| g.expr(then), |g| g.expr(otherwise));
                }
                let (a, b) = (self.expr(then), self.expr(otherwise));
                format!("({c} ? {a} : {b})")
            }
            _ => self.compound(e),
        }
    }

    fn compound(&mut self, e: &Expr) -> String {
        match &e.kind {
            ExprKind::Cast { ty, expr } => match self.enum_cast(e, expr) {
                Some(v) => v,
                // A number made a `decimal`: by its conversion, not Java's cast.
                None if self.types.of(e).map(Type::non_null) == Some(&Type::Decimal) => {
                    let v = self.expr(expr);
                    self.as_decimal(expr, v)
                }
                None => {
                    let v = self.expr(expr);
                    let types = (self.types.of(expr), self.types.of(e));
                    match self.checked_cast(types, &v, e.span) {
                        Some(checked) => checked,
                        // The JVM stores u8 and u16 in an int. Truncate
                        // unchecked integral casts to their authored width.
                        None if matches!(
                            types.0,
                            Some(
                                Type::I8
                                    | Type::I16
                                    | Type::I32
                                    | Type::I64
                                    | Type::U8
                                    | Type::U16
                                    | Type::U32
                                    | Type::U64
                            )
                        ) && matches!(types.1, Some(Type::U8 | Type::U16)) =>
                        {
                            let mask = if types.1 == Some(&Type::U8) {
                                u32::from(u8::MAX)
                            } else {
                                u32::from(u16::MAX)
                            };
                            format!("(({INT}) ({v}) & {mask})")
                        }
                        // A JVM long carries the unsigned word's bits, not
                        // its magnitude. Use the same exact conversion in
                        // generated code, without boxing or decimal storage.
                        None if types.0 == Some(&Type::U64)
                            && matches!(types.1, Some(Type::F32 | Type::F64)) =>
                        {
                            let method = if types.1 == Some(&Type::F32) {
                                "ToSingle"
                            } else {
                                "ToDouble"
                            };
                            format!(
                                "{RUNTIME}.host.{}.{method}({v})",
                                yog_script_ids::clr::UINT64
                            )
                        }
                        None if matches!(types.0, Some(Type::F32 | Type::F64))
                            && types.1 == Some(&Type::U64) =>
                        {
                            format!(
                                "{RUNTIME}.host.{}.FromDouble({v})",
                                yog_script_ids::clr::UINT64
                            )
                        }
                        // Float-to-unsigned casts truncate toward zero, then
                        // saturate to the authored storage width. Java's long
                        // conversion already maps NaN to zero and evaluates v once.
                        None if matches!(types.0, Some(Type::F32 | Type::F64))
                            && matches!(types.1, Some(Type::U8 | Type::U16 | Type::U32)) =>
                        {
                            let (max, storage) = match types.1 {
                                Some(Type::U8) => (u32::from(u8::MAX), INT),
                                Some(Type::U16) => (u32::from(u16::MAX), INT),
                                _ => (u32::MAX, LONG),
                            };
                            format!(
                                "(({storage}) java.lang.Math.min({max}L, java.lang.Math.max(0L, ({LONG}) ({v}))))"
                            )
                        }
                        None => format!("(({}) {v})", self.written(ty, false)),
                    }
                }
            },
            ExprKind::Checked {
                expr: inner,
                checked,
            } => self.checked_expr(inner, *checked),
            ExprKind::Move(inner) => {
                let value = self.expr(inner);
                self.transfer_drop(inner, value)
            }
            ExprKind::NotNull(inner) | ExprKind::TypeArgs { expr: inner, .. } => self.expr(inner),
            ExprKind::Index { expr, args, safe } => self.index_expr(e, expr, args, *safe),
            ExprKind::NewArray { sizes, init, .. } => self.new_array(e, sizes, init.as_deref()),
            ExprKind::Collection(items) => self.collection(e, items),
            ExprKind::Tuple { items, .. } => self.tuple(items),
            ExprKind::Lambda {
                params,
                body,
                asynchronous: true,
            } => self.async_lambda(e, params, body),
            ExprKind::Lambda { params, body, .. } => match self.types.quoted(e).cloned() {
                Some(quoted) => self.quoted_lambda(e, (params, body), &quoted),
                None => self.lambda(e, params, body),
            },
            ExprKind::Switch { expr, arms } => self.switch(e, expr, arms),
            ExprKind::With { expr, inits } => self.with(e, expr, inits),
            ExprKind::Is { expr, pattern } => self.is(expr, pattern),
            ExprKind::As { expr, ty } => {
                let (v, t, tmp) = (self.expr(expr), self.written(ty, true), self.temp());
                format!("({v} instanceof {t} {tmp} ? {tmp} : null)")
            }
            ExprKind::NameOf(inner) => self.code.str(&last_name(inner)),
            ExprKind::TypeOf(ty) => match self.type_value(ty, &|_| None) {
                Some(v) => v,
                None => {
                    self.not_yet("`typeof` of a type parameter", e.span);
                    String::new()
                }
            },
            ExprKind::Macro { name, args } => self.macro_call(e, &name.text, args),
            ExprKind::Default(_) => match self.types.of(e) {
                Some(t) if let Some(z) = self.param_zero(t) => z,
                t => t.map_or(NULL, |t| zero(t)).to_string(),
            },
            _ => {
                self.not_yet("this expression", e.span);
                String::new()
            }
        }
    }

    /// `20t`, `5u8`: a number of its type.
    /// A quantity as written (`250ms`): a number of its unit, a multiple of
    /// seconds as seconds (`0.25`).
    fn unit(&mut self, value: &str, unit: &str, e: &Expr) -> String {
        // The lexer defines suffixed integers as decimal, never Java octal.
        if matches!(unit, "i32" | "i64")
            && let Ok(integer) = value.parse::<u64>()
        {
            return self.number(&integer.to_string(), e);
        }
        let factor = SECOND_SUFFIXES
            .iter()
            .find(|(s, _)| *s == unit)
            .map_or(1.0, |(_, f)| *f);
        match value.parse::<f64>() {
            Ok(v) if factor != 1.0 => self.number(&format!("{:?}", v * factor), e),
            _ => self.number(value, e),
        }
    }

    /// A number written `value`, of the type `e` is where it stands (`1L`
    /// where an `i64` is wanted, `2f` an `f32`).
    fn number(&mut self, value: &str, e: &Expr) -> String {
        match self.types.of(e) {
            Some(Type::U32) => match value.parse::<u32>() {
                Ok(integer) => return format!("{integer}L"),
                Err(_) => {
                    self.not_yet("unsigned 32-bit literal outside its range", e.span);
                    return String::new();
                }
            },
            Some(Type::U64) => match value.parse::<u64>() {
                Ok(integer) => {
                    // JVM long stores the same bits, even above Long.MAX_VALUE.
                    return if let Ok(signed) = i64::try_from(integer) {
                        format!("{signed}L")
                    } else {
                        format!("({}L)", i64::from_ne_bytes(integer.to_ne_bytes()))
                    };
                }
                Err(_) => {
                    self.not_yet("unsigned 64-bit literal outside its range", e.span);
                    return String::new();
                }
            },
            _ => {}
        }
        match self.types.of(e).and_then(primitive) {
            Some(LONG) => format!("{value}L"),
            Some(FLOAT) => format!("{value}f"),
            Some(DOUBLE) => format!("{value}d"),
            Some(p) if p != INT => format!("(({p}) {value})"),
            _ => value.to_string(),
        }
    }

    /// `"a {x} b"`: Java's `+` from a string.
    /// Local `name` (read by `e`) bound raw by a pattern: read as its type.
    fn raw_read(&self, e: &Expr, name: &str) -> Option<String> {
        if !self.raw_bound.contains(name) {
            return None;
        }
        let t = self.types.of(e)?;
        Some(format!("(({}) {})", self.java(t, true), Self::ident(name)))
    }

    /// String `e` (of `segs`): a message template as written (its holes
    /// names, not code), else interpolated.
    fn string(&mut self, e: &Expr, segs: &[StrSeg]) -> String {
        match self.types.template(e) {
            Some(t) => self.code.str(&t.text),
            None => self.interpolated(segs),
        }
    }

    fn interpolated(&mut self, segs: &[StrSeg]) -> String {
        if let [StrSeg::Text(t)] = segs {
            return self.code.str(t);
        }
        let mut parts = vec![self.code.str("")];
        for s in segs {
            match s {
                StrSeg::Text(t) => parts.push(self.code.str(t)),
                StrSeg::Expr(e) => {
                    let v = self.expr(e);
                    parts.push(format!("({})", self.as_text(e, v)));
                }
            }
        }
        format!("({})", parts.join(" + "))
    }

    /// `v` (`e`'s) where text is made of it: a number Java writes its own
    /// way (`2.0`, `true`) written as Yog Script does (`2`, `True`).
    fn as_text(&self, e: &Expr, v: String) -> String {
        self.text_of(self.types.of(e), v)
    }

    /// Value `v` of type `t` as Yog Script writes it in text: a number,
    /// a `bool`, a `decimal`, a `u64` as .NET does (`2`, `True`, unsigned), boxed too; else Java's.
    pub(crate) fn text_of(&self, t: Option<&Type>, v: String) -> String {
        match t.map(Type::non_null) {
            Some(t @ (Type::F32 | Type::F64 | Type::Bool | Type::Decimal | Type::U64)) => {
                match self.index.host(t) {
                    Some(host) => format!("{host}.{TO_STRING}({v})"),
                    None => v,
                }
            }
            // What may hold one boxed: as its own type writes it.
            Some(Type::Object | Type::Dynamic | Type::Param(_)) => {
                match self.index.host(&Type::Object) {
                    Some(host) => format!("{host}.{TO_STRING}({v})"),
                    None => v,
                }
            }
            _ => v,
        }
    }

    fn unary(&mut self, op: UnOp, expr: &Expr) -> String {
        if let Some(v) = self.enum_unary(op, expr) {
            return v;
        }
        if op.steps()
            && let Some(v) = self.property_step(op, expr, None)
        {
            return v;
        }
        match op {
            UnOp::Neg if self.types.of(expr).map(Type::non_null) == Some(&Type::Decimal) => {
                Self::decimal_negated(&self.expr(expr))
            }
            UnOp::Neg => {
                let value_type = self.types.of(expr).map(Type::non_null);
                // Java promotes byte and short to int under unary minus. Yog
                // retains the operand width, including a signed minimum literal.
                let narrow = value_type
                    .filter(|t| matches!(t, Type::I8 | Type::I16))
                    .and_then(primitive);
                if let Some(java) = narrow
                    && let ExprKind::Unit { value, unit } = &expr.kind
                    && matches!(
                        (unit.as_str(), value.as_str()),
                        ("i8", "128") | ("i16", "32768")
                    )
                {
                    return format!("(({java}) (-{value}))");
                }
                let v = self.expr(expr);
                self.checked_neg(self.types.of(expr), &v, expr.span)
                    .unwrap_or_else(|| match narrow {
                        Some(java) => format!("(({java}) (-{v}))"),
                        None => format!("(-{v})"),
                    })
            }
            UnOp::FromEnd => self.counted_back(expr),
            UnOp::Not => format!("(!{})", self.expr(expr)),
            UnOp::BitNot if self.types.of(expr) == Some(&Type::U32) => {
                format!("((~{}) & 4294967295L)", self.expr(expr))
            }
            UnOp::BitNot => format!("(~{})", self.expr(expr)),
            // Steps bind tightest: bare, so one stands as a statement.
            UnOp::Increment => format!("++{}", self.expr(expr)),
            UnOp::Decrement => format!("--{}", self.expr(expr)),
            UnOp::PostIncrement => format!("{}++", self.expr(expr)),
            UnOp::PostDecrement => format!("{}--", self.expr(expr)),
            UnOp::Try => self.try_value(expr),
            UnOp::Await => self.await_value(expr, expr),
        }
    }

    /// `try r`: an `Err` returned from here, else the value.
    fn try_value(&mut self, expr: &Expr) -> String {
        let r = self.expr(expr);
        let err = self.temp();
        // In a machine: kept in a field (an `await` may come after), its
        // `Err` finishing the task.
        let t = if self.machine.is_some() {
            let t = self.types.of(expr).cloned();
            self.field_of_type(t.as_ref(), &r)
        } else {
            let t = self.temp();
            self.code.line(format!("var {t} = {r};"));
            t
        };
        let failed = format!("new {RUNTIME}.Result.Err<>({err}.Error())");
        self.code.open(format!(
            "if ({t} instanceof {RUNTIME}.Result.Err<?, ?> {err})"
        ));
        if let Some(gives) = self.machine.as_ref().map(|m| m.gives.clone()) {
            // The task's own `Result`: Java infers none from the `Err` taken.
            self.async_return(Some(format!("({gives}) ({OBJECT}) {failed}")));
        } else {
            self.code.line(format!("return {failed};"));
        }
        self.code.close("");
        format!("{t}.Unwrap()")
    }

    fn binary(&mut self, e: &Expr, op: BinOp, left: &Expr, right: &Expr) -> String {
        if let Some(v) = self.enum_binary(op, left, right) {
            return v;
        }
        if let Some(v) = self.short_circuit(e, op, (left, right)) {
            return v;
        }
        if op == BinOp::Coalesce
            && let Some(v) = self.coalesce(e, left, right)
        {
            return v;
        }
        let l = self.expr(left);
        if crate::switch::hoists(right) {
            match op {
                BinOp::And => return self.branch_value(e, &l, |g| g.expr(right), |_| FALSE.into()),
                BinOp::Or => return self.branch_value(e, &l, |_| "true".into(), |g| g.expr(right)),
                _ => {}
            }
        }
        let l = self.ordered_before(
            l,
            left,
            crate::machine::awaits(right),
            crate::switch::hoists(right),
        );
        let r = self.expr(right);
        if self.is_decimal(e, left, right)
            && let Some(v) = self.decimal_binary(op, (left, l.clone()), (right, r.clone()))
        {
            return v;
        }
        // Text put together: each piece written as Yog Script writes it.
        let (l, r) = if op == BinOp::Add && self.types.of(e) == Some(&Type::String) {
            (self.as_text(left, l), self.as_text(right, r))
        } else {
            (l, r)
        };
        // A checked non-null scalar may still be boxed by Java generic
        // storage (List<T>, Ref<T>, generic calls). Force scalar equality,
        // never Java reference identity. This also keeps IEEE == semantics
        // rather than Objects.equals' NaN/signed-zero behavior.
        if matches!(op, BinOp::Eq | BinOp::NotEq)
            && let (Some(left), Some(right)) = (
                self.types.of(left).and_then(primitive),
                self.types.of(right).and_then(primitive),
            )
        {
            return format!("((({left}) ({l})) {} (({right}) ({r})))", op_text(op));
        }
        if matches!(op, BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq)
            && self.types.of(left) == Some(&Type::U64)
            && self.types.of(right) == Some(&Type::U64)
        {
            return format!(
                "({LONG_CLASS}.{COMPARE_UNSIGNED}({l}, {r}) {} 0)",
                op_text(op)
            );
        }
        // A u64 uses a signed long carrier, but division/remainder must
        // interpret both operands as unsigned (including the high bit).
        if matches!(op, BinOp::Div | BinOp::Rem)
            && self.types.of(left) == Some(&Type::U64)
            && self.types.of(right) == Some(&Type::U64)
        {
            let method = if op == BinOp::Div {
                DIVIDE_UNSIGNED
            } else {
                REMAINDER_UNSIGNED
            };
            return format!("{LONG_CLASS}.{method}({l}, {r})");
        }
        // A Yog u32 is a nonnegative Java long. Its shifts use the
        // language's 32-bit mask, not Java's 64-bit long shift count, and
        // unchecked arithmetic wraps to 32 bits before any outer use.
        if self.types.of(left) == Some(&Type::U32) && self.types.of(e) == Some(&Type::U32) {
            match op {
                BinOp::Shl => return format!("(({l} << (({r}) & 31)) & 4294967295L)"),
                BinOp::Shr => return format!("({l} >>> (({r}) & 31))"),
                BinOp::Add | BinOp::Sub | BinOp::Mul
                    if !self.checked && self.types.of(right) == Some(&Type::U32) =>
                {
                    return format!("(({l} {} {r}) & 4294967295L)", op_text(op));
                }
                _ => {}
            }
        }
        let objects =
            !matches!(self.types.of(left).map(|t| t.non_null()), Some(t) if primitive(t).is_some());
        match op {
            BinOp::Eq if objects => format!("{OBJECTS}.{EQUALS}({l}, {r})"),
            BinOp::NotEq if objects => format!("!{OBJECTS}.{EQUALS}({l}, {r})"),
            BinOp::Coalesce => format!("{OBJECTS}.{REQUIRE_NON_NULL_ELSE}({l}, {r})"),
            BinOp::In => self.contains(right, &l, &r),
            _ => self
                .checked_binary(self.types.of(e), op, (&l, &r), e.span)
                .unwrap_or_else(|| format!("({l} {} {r})", typed_op_text(op, self.types.of(left)))),
        }
    }

    /// Bind a nullable value exactly once, using a Java 17 type pattern
    /// for reifiable values and a typed temporary for erased values. Only
    /// the absent branch computes the default. Primitive results are
    /// explicitly unboxed; no Optional or closure is allocated.
    fn coalesce(&mut self, e: &Expr, left: &Expr, right: &Expr) -> Option<String> {
        if self.types.of(left) == Some(&Type::Null) {
            return Some(self.expr(right));
        }
        let Type::Nullable(inner) = self.types.of(left)? else {
            return None;
        };
        let scalar = primitive(inner);
        let boxed = self.java(inner, true);
        let reifiable = scalar.is_some()
            || matches!(inner.as_ref(), Type::String | Type::Decimal | Type::Game(_))
            || matches!(inner.as_ref(), Type::Own(_, args) if args.is_empty());
        let name = self.temp();
        let value = if self.types.of(e).is_some_and(Type::is_nullable) {
            name.clone()
        } else {
            scalar.map_or_else(|| name.clone(), |scalar| format!("(({scalar}) {name})"))
        };
        let l = self.expr(left);
        if crate::switch::hoists(right) {
            self.code.line(format!("{boxed} {name} = {l};"));
            return Some(self.branch_value(
                e,
                &format!("{name} != {NULL}"),
                |_| value,
                |g| g.expr(right),
            ));
        }
        if reifiable && boxed != OBJECT {
            let r = self.expr(right);
            Some(format!(
                "((({OBJECT}) ({l}) instanceof {boxed} {name}) ? {value} : {r})"
            ))
        } else {
            // Erased types cannot be pattern-matched against a type parameter
            // or a parameterized class. Declare the real carrier, but assign
            // it in the expression so earlier arguments still run first.
            self.code.line(format!("{boxed} {name};"));
            let r = self.expr(right);
            Some(format!("(({name} = {l}) != {NULL} ? {value} : {r})"))
        }
    }

    /// Branches which need statements belong inside the selected Java branch.
    /// A typed local joins the two paths without allocating closures or
    /// evaluating a switch, try, or with expression on the untaken path.
    pub(crate) fn branch_value(
        &mut self,
        e: &Expr,
        condition: &str,
        then: impl FnOnce(&mut Self) -> String,
        otherwise: impl FnOnce(&mut Self) -> String,
    ) -> String {
        let ty = self
            .types
            .of(e)
            .map_or_else(|| OBJECT.into(), |t| self.java(t, false));
        let result = self.temp();
        self.code.line(format!("{ty} {result};"));
        self.code.open(format!("if ({condition})"));
        let v = then(self);
        self.code.line(format!("{result} = {v};"));
        self.code.close("");
        self.code.open("else");
        let v = otherwise(self);
        self.code.line(format!("{result} = {v};"));
        self.code.close("");
        result
    }

    /// Save an earlier operand when the next expression emits statements
    /// before the enclosing expression. Awaiting uses the existing machine
    /// field, synchronous effects use a local with no heap allocation.
    pub(crate) fn ordered_before(
        &mut self,
        value: String,
        e: &Expr,
        later_awaits: bool,
        later_hoists: bool,
    ) -> String {
        if self.machine.is_some() && later_awaits {
            return self.kept_before(value, e, later_awaits);
        }
        if !later_hoists || value.is_empty() || matches!(e.kind, ExprKind::Null) {
            return value;
        }
        let name = self.temp();
        // Lambdas need a target type; other values retain the exact JVM
        // carrier (including ref cells and already checked conversions).
        let ty = match self.types.of(e) {
            Some(t @ Type::Fn(..)) => self.java(t, false),
            _ => "var".into(),
        };
        self.code.line(format!("{ty} {name} = {value};"));
        name
    }

    /// `x in r`: a range's ends compared, a collection's `contains`.
    fn contains(&mut self, right: &Expr, x: &str, r: &str) -> String {
        if let ExprKind::Range {
            from,
            to,
            inclusive,
        } = &right.kind
        {
            let (a, b) = (self.expr(from), self.expr(to));
            let cmp = if *inclusive { "<=" } else { "<" };
            return format!("({a} <= {x} && {x} {cmp} {b})");
        }
        match self.types.of(right).map(Type::non_null) {
            Some(Type::Own(..)) => format!("{r}.Contains({x})"),
            _ => format!("{r}.contains({x})"),
        }
    }

    fn lambda(
        &mut self,
        e: &Expr,
        params: &[yog_script_analyze::ast::LambdaParam],
        body: &LambdaBody,
    ) -> String {
        let void = matches!(self.types.of(e), Some(Type::Fn(_, ret)) if **ret == Type::Void);
        let takes_none = matches!(self.types.of(e), Some(Type::Fn(p, _)) if p.is_empty());
        let names = self.lambda_names(params, takes_none);
        self.lambda_of(&names, body, void)
    }

    /// A lambda's parameters' names; none named: `it`, when its delegate
    /// takes one (`takes_none`: none).
    pub(crate) fn lambda_names(
        &self,
        params: &[yog_script_analyze::ast::LambdaParam],
        takes_none: bool,
    ) -> Vec<String> {
        if params.is_empty() && takes_none {
            Vec::new()
        } else if params.is_empty() {
            vec![yog_script_analyze::ast::IT.to_string()]
        } else {
            params.iter().map(|p| self.local_name(&p.name)).collect()
        }
    }

    /// Java's lambda of `names` running `body`; `void`: it gives nothing.
    pub(crate) fn lambda_of(&mut self, names: &[String], body: &LambdaBody, void: bool) -> String {
        let head = format!("({}) ->", names.join(", "));
        // Its body written apart: what it computes first stays inside it,
        // its `return` its own (not an `async` method's around it).
        let outer = std::mem::take(&mut self.code);
        let machine = self.machine.take();
        let flags = std::mem::take(&mut self.drop_flags);
        self.code.open(&head);
        match body {
            // A value given to nothing: a statement, as one written alone.
            LambdaBody::Expr(body) if void => self.expr_stmt(body),
            LambdaBody::Expr(body) => {
                let v = self.handed_expr(body);
                self.code.line(format!("{RETURN} {v};"));
            }
            LambdaBody::Block(stmts) => {
                self.with_boxed(stmts, |g| {
                    for s in stmts {
                        match s {
                            // Its last expression, without `;`: its value.
                            Stmt::Value(v) if !void => {
                                let v = g.handed_expr(v);
                                g.code.line(format!("{RETURN} {v};"));
                            }
                            Stmt::Value(v) => g.expr_stmt(v),
                            s => g.stmt(s),
                        }
                    }
                });
            }
        }
        self.code.close("");
        self.machine = machine;
        self.drop_flags = flags;
        let text = std::mem::replace(&mut self.code, outer).finish();
        text.trim_end().to_string()
    }
}

/// Choose the JVM operator from the checked left operand, including compound assignments.
pub(crate) fn typed_op_text(op: BinOp, left: Option<&Type>) -> &'static str {
    if op == BinOp::Shr && left.map(Type::non_null) == Some(&Type::U64) {
        UNSIGNED_SHR
    } else {
        op_text(op)
    }
}

pub(crate) fn op_text(op: BinOp) -> &'static str {
    match op {
        BinOp::Or => "||",
        BinOp::And => "&&",
        BinOp::Eq => "==",
        BinOp::NotEq => "!=",
        BinOp::Lt => "<",
        BinOp::LtEq => "<=",
        BinOp::Gt => ">",
        BinOp::GtEq => ">=",
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::BitAnd => "&",
        BinOp::BitOr => "|",
        BinOp::BitXor => "^",
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
        BinOp::Coalesce | BinOp::In => "",
    }
}

/// Character `c` as a Java `char` literal, of its Java string (`quoted`):
/// the string's escapes, a quote unescaped, an apostrophe escaped.
fn java_char(c: char, quoted: &str) -> String {
    use yog_script_analyze::token::QUOTE as APOSTROPHE;
    let inner = quoted
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(quoted);
    match c {
        '"' => format!("{APOSTROPHE}{c}{APOSTROPHE}"),
        APOSTROPHE => format!("{APOSTROPHE}\\{APOSTROPHE}{APOSTROPHE}"),
        _ => format!("{APOSTROPHE}{inner}{APOSTROPHE}"),
    }
}

/// A type's zero value (`default(T)`).
/// A value of `t` before one's set: its zero, `false`, `null`.
pub(crate) fn zero(t: &Type) -> &'static str {
    match primitive(t) {
        Some(BOOLEAN) => FALSE,
        Some(CHAR) => ZERO_CHAR,
        Some(_) => ZERO,
        None => NULL,
    }
}

fn last_name(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Ident(n) => n.clone(),
        ExprKind::Member { name, .. } => name.text.clone(),
        _ => String::new(),
    }
}
