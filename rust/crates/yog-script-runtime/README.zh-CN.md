# yog-script-runtime

用于已编译 Yog Script 任务的原生执行基础。编译器负责生成类型安全的状态帧、
暂停点和继续执行状态；调度器只动态分配已经就绪的帧。

`Task<T>` 的所有观察者共享同一个终态结果，不会重复执行或深拷贝用户对象。
`TaskCompletionSource<T>` 设置成功、失败或取消结果。等待不会阻塞工作线程，
取消单个观察者不会取消生产者。

经检查的标量 await 表达式通过按值观察者借用任务：已就绪的成功结果直接复制，已完成的挂起任务重用原有终态锁和等待者注册表，无需克隆任务句柄或结果 Arc。故障、取消及移除观察者保持原语义。宿主调用及引用载荷的公开拥有式 TaskFuture/TaskOutcome 路径不变。 丢弃物化 await 的结果时直接借用完成状态，包括非 Copy 结果。相同终态与等待者注册表保留故障、取消及重复结果观察，无需克隆被丢弃的载荷或任务句柄。

原生代码生成支持局部 `TaskCompletionSource` 和标量
`TaskCompletionSource<T>`，通过同一共享完成状态的 `ScriptCompletionSource<T>`
实现 Task、SetResult/TrySetResult、SetCanceled/TrySetCanceled 及
SetException/TrySetException（内置 Error 的字符串字面量或拥有所有权的 string 参数）、
重复等待和状态属性。
丢弃源不会使已发布的未完成任务失败；被拒绝的 TrySetResult 和
TrySetException 不分配结果内存。暂不支持任意逃逸别名、Error 对象身份和通用字符串计算。

`Scheduler` 在 Tokio 的多线程工作窃取池中调度 futures。
`CancellationSource` 与 `CancellationToken` 提供共享的协作式取消信号；
`spawn_with_cancellation` 同时等待取消和任务结果。取消只在暂停点生效。

在捕获 unwind 的边界，先保存原始任务故障，再释放 panic 载荷。即使自定义载荷的析构函数再次 panic，也不会将原始故障替换为取消、其他错误消息或同步 unwind。此规则适用于立即执行和挂起的原生帧以及直接和并行的拥有式批处理；panic hook 仍正常执行。

显式连接 runtime 的实验性生成模式已经支持有限的标量 async
（`i32`、`i64`、`f32`、`f64`、`bool`）、等待 Task、
计时器和取消；已就绪的任务无需启动新调度器。`f32` 任务及通道保留原始位宽和传输位，
已就绪的 `YogTask<f32>` 仅占四字节且无需分配；IEEE 浮点除法和取余（包括零除数）不会抛出异常。
链接令牌和截止时间复用现有线程池。
通用 async 代码生成和 select 仍在开发中。

直接等待 Task.Delay 支持 Seconds 和 TimeSpan 参数及可选的取消令牌。
TimeSpan 保留精确的 100 纳秒刻度；带令牌的非法持续时间先验证并报告错误。
计时器融合到当前帧，不创建子任务；零持续时间仍使用共享计时器。
局部变量保存的 Task.Delay 调用立即启动，并独立于观察者运行，只需要一个计时任务。
支持重复等待和状态属性；丢弃句柄不会停止计时器。有效延迟如果已取消，
不会调度计时器。已物化的延迟从令牌同步发布取消状态，即使计时帧尚未首次轮询。到期和调度器关闭时释放注册，不创建额外工作线程或任务。直接 await 仍为协作式取消。暂不支持通用持续时间表达式和逃逸的 Task 别名。

## 内存通道

`Channel<T>::bounded`/`unbounded` 提供 MPMC 队列，共享可克隆的根、
Reader 和 Writer。`create_bounded(i32, mode)` 检查正容量，不预分配缓冲区。
Wait、DropNewest、DropOldest 和 DropWrite 复用同一队列；等待不阻塞工作线程，
不创建子任务或额外调度器。

显式关闭停止接收新项目，拒绝待处理的写入，保留已经接收的项目供读取。
Completion 仅在首次观察时分配共享状态，并在队列清空后完成。
原生标量 YS 子集支持 CreateBounded/CreateUnbounded、Reader/Writer、
TryWrite、Complete 以及直接等待 ReadAsync、WriteAsync、WaitToReadAsync 和 Completion。
也支持将这些操作保存为不可变的局部 Task，重复等待并读取非阻塞状态属性。
`read_task`、`write_task` 和 `wait_to_read_task` 在共享队列内注册等待操作，
无需额外工作任务或进入调度器。释放容量时原子接收已登记的写入；观察者取消不会
取消对应的通道操作。关闭拒绝剩余等待操作，所有端点消失时释放完成源。
动态满载模式、逃逸的 Task 别名、select 和任意泛型编译仍待实现。

## 异步信号量

实验性原生 `--runtime` 后端支持 System.Threading.Semaphore 的拥有型参数或
不可变局部构造（一个或两个 i32 参数），以及 WaitAsync、CurrentCount、Release。
Semaphore 与 CancellationToken 的精确不可变局部别名只克隆共享句柄，原句柄跨 await 仍可用；帧内通过构造函数或 Linked 创建的 CancellationTokenSource 的精确不可变局部别名借用同一取消源，跨 await 保留唯一释放所有者且无需新分配。不支持可变、重新绑定或逃逸的取消源。
JVM 和 Rust 均验证初始容量和释放数量，防止整数溢出及部分状态更新。
WaitAsync 立即预留许可或按 FIFO 排队，重复等待不会重复获取许可，
丢弃观察者也不会撤销预留。直接 await 降级为 acquire().await?，
许可就绪时不创建中间 Task 或更新引用计数；等待路径共享相同队列，
无需独立工作线程或定时器。释放在短临界区提交，然后在锁外通知等待者。
WaitAsync(CancellationToken) 在两个后端使用同一许可队列。预先取消不消耗许可，
取消待处理请求会从队列移除；释放与取消竞争在准入锁内只选择一个结果。
直接 await 融合到状态机，就绪与预先取消的原生路径均无分配。
此子集仍不支持原生阻塞 Wait 和超时重载。
本地 EPYC 9V45/Rust 1.100 基准（CPU 3/4）：物化 Task 约 56 ns，
直接等待约 26 ns，两种已预热路径均无分配；不代表整个应用性能。

精确的不可变标量 Task<T> 与 Task 局部别名共享同一完成状态；仅就绪的标量任务直接复制已计算值，不分配内存。已物化的标量或 void WhenAny 外层任务的精确不可变别名也只克隆共享句柄，重复观察保留原始获胜任务。不支持可变、逃逸、数组结果或其他未支持的嵌套结果别名。

### 共享任务结果

Task::start_shared 复用已有的 Arc<T>，避免 Arc<Arc<T>> 包装，
同时使用同一先行 poll、调度器和完成状态。普通 Task 和取消语义不变。
EPYC 9V45/Rust 1.100 本地 Release 基准（CPU 3/4）：嵌套结果约 45–46 ns，
共享结果约 31–32 ns；就绪调用的分配次数由两次降为一次。
这是结果发布基准，并非整个 DI 图的吞吐量。

Task 观察者的 waker 克隆、替换、取消和通知都不会在共享终态锁内调用执行器。
克隆期间的完成会被立即观察；一个通知发生 panic 不会阻塞其他观察者。
通知全部完成后继续传播首个 panic，若生产者已在展开则保留其原始 panic。

原生信号量与通道的已提交批次在传播首个回调 panic 前完成全部操作，
包括可读通知、关闭和取消，即使被拒绝值的析构发生 panic。
回调在准入锁外执行；单许可释放及无延迟操作的通道快速路径不变。

原生任务组合在释放输入结果的析构函数发生 panic 时仍会发布已选定的终态。
其余观察者订阅会解除，保留的输入结果分别释放，下游观察者在第一个清理 panic
传播前收到选定的结果；独立输入任务不会被取消。
