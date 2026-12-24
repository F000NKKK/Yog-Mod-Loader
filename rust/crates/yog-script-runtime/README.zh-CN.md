# yog-script-runtime

用于已编译 Yog Script 任务的原生执行基础。编译器负责生成类型安全的状态帧、
暂停点和继续执行状态；调度器只动态分配已经就绪的帧。

`Task<T>` 的所有观察者共享同一个终态结果，不会重复执行或深拷贝用户对象。
`TaskCompletionSource<T>` 设置成功、失败或取消结果。等待不会阻塞工作线程，
取消单个观察者不会取消生产者。

`Scheduler` 在 Tokio 的多线程工作窃取池中调度 futures。
`CancellationSource` 与 `CancellationToken` 提供共享的协作式取消信号；
`spawn_with_cancellation` 同时等待取消和任务结果。取消只在暂停点生效。

通用 pending 状态机代码生成尚未接入本库；已经证明立即完成的任务仍使用
原生内联路径。后续将实现父子上下文、截止时间、通道和通用 select。
