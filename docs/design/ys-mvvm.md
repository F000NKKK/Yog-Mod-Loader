# Yog Script-authored MVVM screens

The XML declaration, native widget tree, layout, drawing and input remain
unchanged. The root's `x:Language` selects the authored expression language,
not the script compilation target. Omit it or use `Rust` to retain the
existing Rust generator. Explicit `YogScript` selects the JVM binding bridge.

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
tooltip, and boolean enabled, visible and checked. TextBox text supports
two-way assignment and `BindBack`. Static markup and localization keep
using the existing native generator. The JVM bridge checks authored
expressions against the actual view-model type at script compilation.

For a WPF/WinUI-style command property, import `System.Input` in the view
model, expose an `ICommand` (for example a `RelayCommand` created with its
execute and optional availability delegates), and write:

```xml
<Button text="Submit" command="{x:Bind SubmitCommand}"/>
```

The snapshot evaluates `CanExecute(null)`; if the markup also defines an
`enabled` condition, the two checks are combined. Dispatch checks both
conditions again on the current model before executing the command, so a
stale enabled button cannot execute a now-disabled command. `ICommand`
exposes the instance `CanExecuteChanged` event and `RelayCommand` exposes
`NotifyCanExecuteChanged()`. The existing batch snapshot still updates the
native widget; an event is not a separate bus or JNI call. This initial
command-property path is for screen commands without a parameter; the
existing call form (`{x:Bind Submit()}`) remains available, including row
commands. Code-behind `x:Class`, typed command parameters and native
Yog Script MVVM are forthcoming.

ListView and ItemsControl project their entire item collection and template
bindings into typed row records in that same snapshot. Native ItemsHost keeps
row instances by key; expose a stable model key for commands and selection.
The command uses the rendered key, not the current index, and is ignored
when the key has disappeared or is ambiguous. A selection is a nullable
string key and may write back via a property or BindBack. Existing reusable
components also accept string-valued properties from the script snapshot,
both directly and inside item templates.

Yog Script-authored component expressions, ContentPresenter, nested lists,
two-way row fields, dynamic paint/size bindings and explicit binding fallback
are not implemented yet.
Unsupported targets fail rather than treating script syntax as Rust. The
native Rust script compilation target is separate and not enabled by this
feature.
