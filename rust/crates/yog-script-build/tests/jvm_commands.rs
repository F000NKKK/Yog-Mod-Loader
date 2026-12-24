//! WPF-style command behavior and instance-specific event subscriptions.
mod support;

#[test]
fn command_events_are_instance_local_and_unsubscribe_through_interface() {
    let source = r#"using System.Input;
public class Observer {
    public i32 Raised = 0;
    public void OnChanged(object? sender, EventArgs e) { Raised += 1; }
    public void Subscribe(ICommand command) { command.CanExecuteChanged += OnChanged; }
    public void Unsubscribe(ICommand command) { command.CanExecuteChanged -= OnChanged; }
}"#;
    let Some(result) = support::run(
        &[("Observer.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var observer = new t.ObserverScript.Observer();
        var count = new java.util.concurrent.atomic.AtomicInteger();
        var allowed = new java.util.concurrent.atomic.AtomicBoolean(false);
        var first = new dev.yog.script.input.RelayCommand(p -> count.incrementAndGet(), p -> allowed.get());
        var second = new dev.yog.script.input.RelayCommand(p -> count.incrementAndGet());
        dev.yog.script.input.ICommand command = first;
        observer.Subscribe(command);
        second.NotifyCanExecuteChanged();
        if(observer.Raised!=0 || command.CanExecute(null)) return "event or guard shared";
        allowed.set(true);
        first.NotifyCanExecuteChanged();
        if(observer.Raised!=1 || !command.CanExecute(null)) return "command not notified";
        command.Execute(null);
        observer.Unsubscribe(command);
        first.NotifyCanExecuteChanged();
        return observer.Raised==1 && count.get()==1 && second.CanExecute(null) ? "PASS" : "FAIL";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
