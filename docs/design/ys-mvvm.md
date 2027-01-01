# Yog Script-authored MVVM screens

The XML declaration, native widget tree, layout, drawing and input remain
unchanged. The root's `x:Language` selects the authored expression language,
not the script compilation target. Omit it or use `Rust` to retain the
existing Rust generator unless `x:Class` is specified. Explicit `YogScript`
or `x:Class` selects the JVM binding bridge.

For example, place these authored files under `src/Views/`:

**Workbench.yui**

```xml
<?xml version="1.0" encoding="utf-8"?>
<Screen id="demo:workbench" x:Language="YogScript"
        x:ViewModel="WorkbenchViewModel" width="176" height="166">
    <Column gap="4">
        <Label text="{x:Bind Text}" visible="{x:Bind Visible}"/>
        <TextBox text="{x:Bind Text, Mode=TwoWay}"/>
        <Button text="Submit" enabled="{x:Bind Enabled}"
                command="{x:Bind Submit()}"/>
    </Column>
</Screen>
```

**WorkbenchViewModel.ys**

```csharp
public class WorkbenchViewModel {
    public string Text = "";
    public bool Visible = true;
    public bool Enabled = true;

    public void Submit() {
        Text = Text + "!";
        Enabled = false;
    }
}
```

**Workbench.ys**

```csharp
public static class Workbench {
    public static bool Open() => ViewsWorkbenchViewHost.Open();
    public static bool Close() => ViewsWorkbenchViewHost.Close();
}
```

The generated host class name is the PascalCase project-relative view path
(without `src/` and its extension) followed by `ViewHost`. Keep view paths
and resulting class names unique. Use one authored class per source and
put authored `test "…"` blocks in a separate test source.

Use the SDK-compatible `yog-kit` dependency in the mod's `yog.toml`, as for
Rust MVVM. A script-only mod gets a generated native crate root that registers
its script-backed screens. A mixed Rust/Script mod uses the existing
`ui_include!`/registration convention for each generated view.

## Compiled boundary

The generator produces both the native `obj/generated/Views/Workbench.g.rs`
and a generated script companion in `obj/generated/`. Neither is authored
or committed. The companion owns the typed view model and evaluates a single
typed snapshot containing the current properties. Its command and text-change
handler mutates the model on the JVM. One existing Yog bus call crosses the
runtime boundary to obtain a snapshot, or dispatch a user action; the Rust
adapter compares fields via the existing `Slot` updates. There are no
individual property or widget JNI calls.

The implemented script binding targets are string text, placeholder and
tooltip, boolean enabled, visible and checked, `f32` pixel dimensions and
numeric styles (`w`, `h`, `min_w`, `min_h`, `gap`, `flex`, `font_scale`),
and `u32` ARGB colors (`color`, `bg`, `focus_color`). Numeric style changes
use the shared native relayout path; color changes use repaint. These typed
bindings work on the screen and in item templates, in the same batched
snapshot. TextBox text supports two-way assignment and `BindBack`. Static
markup and localization keep using the existing native generator. The JVM
bridge checks expressions against the actual view-model type at script
compilation.

```xml
<Column h="{x:Bind FillHeight}" bg="{x:Bind FillColor}"/>
```

`FillHeight` is an `f32` pixel value; `FillColor` is a `u32` ARGB value,
including alpha (for example `0xFF112233`). No string conversion or
per-widget service is needed.

For a WPF/WinUI-style command property, import `System.Input` in the view
model, expose an `ICommand` (for example a `RelayCommand` created with its
execute and optional availability delegates), and write:

```xml
<Button text="Submit" command="{x:Bind SubmitCommand}"/>
```

A one-way command parameter can be bound directly, including in an item
template with an explicit stable key:

```xml
<Button command="{x:Bind ApplyCommand}" command_parameter="{x:Bind SelectedId}"/>
<Button command="{x:Bind vm.MarkCommand}" command_parameter="{x:Bind Id}"/>
```

The snapshot evaluates `CanExecute(parameter)` (or `null` when omitted);
an explicit `enabled` condition is combined with this check. Dispatch
checks the current model, evaluates the parameter once when enabled, and
uses the same checked value for `CanExecute` and `Execute`. The current
parameter path accepts copy-safe types such as primitives and immutable
records, not owned non-copyable values. The compiler rejects the latter
rather than cloning them or evaluating the expression twice. The native
request still contains only its operation and optional rendered row key.
Stale, disabled, missing or duplicate rows cannot execute a command. `ICommand`
exposes the instance `CanExecuteChanged` event and `RelayCommand` exposes
`NotifyCanExecuteChanged()`. The existing batch snapshot still updates the
native widget; an event is not a separate bus or JNI call. This initial
command-property path supports the screen and keyed item templates; the
existing call form (`{x:Bind Submit()}`) remains available, including row
commands. Borrowed non-copyable command parameters and native Yog Script
MVVM are forthcoming.

## Authored code-behind

Use `x:Class` on a Screen to select an actual authored Yog Script instance.
No extra language header is needed. With `x:ViewModel`, the generated host
keeps the existing `Model` field and creates one `CodeBehind` instance with
that same model as its constructor argument. Ordinary `x:Bind` expressions
still address the view model. Without `x:ViewModel`, the class itself is the
binding root and `Model`/`CodeBehind` refer to the same instance. `x:Create`
continues to construct the model (or the sole class). Rust-language screens
and components do not accept `x:Class`.

```xml
<Screen id="demo:workbench" x:Class="WorkbenchView"
        x:ViewModel="WorkbenchViewModel" width="176" height="166">
    <TextBox text="{x:Bind Text}" on_change="Changed" on_submit="Submitted"/>
    <Button enabled="{x:Bind Enabled}" on_click="Submit"/>
</Screen>
```

```csharp
public class WorkbenchView {
    private readonly WorkbenchViewModel _model;
    public WorkbenchView(WorkbenchViewModel model) { _model = move model; }
    public void Changed(string text) { _model.Text = text; }
    public void Submitted(string text) { _model.Text = text; Submit(); }
    public void Submit() { _model.Submit(); }
}
```

On a screen-level Button/ToggleButton, `on_click` names a zero-argument
instance handler and cannot be paired with `command`/`command_parameter`.
On TextBox, `on_change` names a handler receiving the new string, with a
bound `text` for rendering. The handler is the write-back operation, not a
second event in addition to an automatic setter, and cannot be paired with
`BindBack` or `Fallback`. A screen-level TextBox can also name an
`on_submit` instance handler taking one string. Enter/keypad Enter passes
the actual text from the native TextSubmitted event, even without a text
binding; it is not a second TextChanged event and never auto-writes the
model. It cannot be combined with command/command_parameter. This extension
appends new operations after existing commands and writebacks, retaining
their operation numbers and snapshot fields. The generated bridge invokes the actual checked
class method and snapshots the same model afterward. Row handlers, partial
class augmentation and named-widget fields are not yet part of this path. Existing MVVM command bindings and their keyed row
behavior remain unchanged. The native generated adapter retains its existing public operations and
snapshot layout, with new submit operations appended; no additional bus or JNI call per submit is required.
The script-only native registration uses the same root selector as codegen.


ListView and ItemsControl project their entire item collection and template
bindings into typed row records in that same snapshot. Native ItemsHost keeps
row instances by key; expose a stable model key for commands and selection.
The command uses the rendered key, not the current index, and is ignored
when the key has disappeared or is ambiguous. A selection is a nullable
string key and may write back via a property or BindBack. Existing reusable
components also accept string-valued properties from the script snapshot,
both directly and inside item templates.

Yog Script-authored component expressions, ContentPresenter, nested lists,
two-way row fields and explicit binding fallback are not implemented yet.
Unsupported targets fail rather than treating script syntax as Rust. The
native Rust script compilation target is separate and not enabled by this
feature.

### Screen registration ownership

Script-backed screens are automatically registered by the generated mod
root unless their root element sets `x:Registration="Manual"`. The explicit
`Automatic` value is equivalent to omitting the attribute. Manual ownership
keeps both generated bindings unchanged and allows the mod to register the
native adapter with its normal `ui_include!` and `register(registry)` flow,
including conditional registration. It is valid only on a Yog Script Screen.
Rust roots and legacy host-owned entry points retain their existing ownership.

A root `Screen` with `x:Class` may also declare `on_open="Opened"` and
`on_close="Closed"`. Each names a checked zero-argument instance handler.
The existing native Kit host calls it on each opening or closing of the
screen, using the same typed operation service and the same authored
code-behind instance. The hooks are optional and their operation numbers
follow all widget commands and text submissions. They are rejected on
nested elements and on screens without `x:Class`.
