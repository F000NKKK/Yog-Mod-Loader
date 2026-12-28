# yog-di

面向 Rust 应用组合根的类型安全依赖注入容器。

服务是具体类型或 trait 对象，每个未限定或类型限定的服务身份只能注册一次。工厂显式声明依赖项，
并接收类型安全的 `Arc`，而不是获得一个服务定位器。容器会在调用工厂之前
验证依赖图。应在应用边缘解析服务，将它们传给构造函数，随后直接调用对象。

`ContainerBuilder` 按服务类型注册工厂。依赖项使用 `()`、
`dependency::<T>()` 或任意嵌套的依赖对。`try_register` 支持可能失败的工厂；
失败的激活不会被缓存。

### 类型限定服务

`register_keyed::<T, TKey, _, _>` 可按类型限定符注册同一接口的多个实现，
各自拥有独立生命周期。使用 `keyed_dependency::<T, TKey>()` 声明依赖，
用 `resolve_keyed::<T, TKey>()` 解析。支持 `keyed_instance`、
可失败及异步注册、`resolve_keyed_async` 和 `on_dispose_keyed_async`。
限定符可以是嵌套泛型类型，不使用字符串键，也不回退到其他实现。
原有的图、缓存、模块及逆序释放机制根据精确类型对运行；TypeId 不对名字进行哈希。

### 注册检查

`container.is_registered::<T>()` 和 `scope.is_registered::<T>()` 查询不可变的注册元数据，
不调用工厂。使用 `is_registered_keyed::<T, Key>()` 查询精确的限定键。
异步服务也视为已注册，不回退到默认键。释放后仍可查询元数据；解析服务仍要求
生命周期处于打开状态并使用正确的激活模式。

### 功能模块

实现 `Module::load(&self, builder: &mut ContainerBuilder)` 来声明模块的类型安全服务。
`builder.register_module(&module)?` 支持具体模块、trait 对象和嵌套模块。
模块首先在独立的组合构建器中暂存注册项；加载失败或重复注册不会修改外部构建器。
第一个成功的模块直接移交描述符存储，无需再次合并。
跨模块依赖在 Build 时统一验证，后续激活和释放继续使用原有依赖图，不保留模块对象。
模块只能为自身暂存的注册项设置释放回调；事务回滚仅涉及注册描述符，不撤销任意外部副作用。

原生异步激活将类型化依赖对的具体 future 保存在单个外层擦除激活中，无需为每个依赖对或输入单独分配 future。保持声明顺序、错误、取消及重试语义；原有公开的 boxed future 解析方法仍可用。

`register_async` 和 `try_register_async` 注册异步工厂。
`scope.resolve_async::<T>().await` 解析其声明的依赖图，包括依赖异步服务的
同步工厂。普通 `resolve` 在运行工厂之前拒绝此类图。并发解析共享同一次
单例或作用域激活；等待期间不持有缓存锁。失败或取消会释放激活预约，
唤醒等待者以重试。成功发布服务时，整个等待缓冲区被移出，
在锁外唤醒仍有效的等待者并释放峰值分配；失败时保留可复用的槽供重试。纯同步工厂仍在调用方执行。异步激活不依赖特定执行器。在支持展开的构建中，一个执行器唤醒回调的 panic
不会跳过其他等待者的通知。通知完成后继续传播首个唤醒 panic；如果激活已在展开，
则保留原始激活 panic，执行器 panic 仍由 panic hook 观察。分别释放被抑制的 panic 载荷；即使载荷的析构函数再次 panic，也不会中断通知或替换原始激活 panic。

### 异步生命周期释放

注册 scoped 或 singleton 服务之后，使用
`builder.on_dispose_async::<T, _, _>(callback)` 添加类型安全的异步释放回调。
`scope.dispose_async().await` 关闭作用域，并以依赖顺序的逆序释放已激活的对象。
释放所有作用域与根容器克隆之后，`container.dispose_async().await` 释放单例。
取消等待会保留已暂停的 Future，后续调用继续执行，不重复回调。
所有失败均会汇总，剩余回调仍会执行；在 unwind 构建中也捕获回调创建、
轮询和销毁时的 panic，以及没有回调的缓存对象销毁时的 panic。
销毁之前的错误仍然保留。分别释放捕获的 panic 载荷；载荷析构时的再次 panic 不会替换原始诊断或中断剩余释放。
在支持展开的构建中，即使用户析构函数或未完成的释放器发生 panic，隐式生命周期释放仍按逆依赖顺序释放剩余缓存句柄。若没有外层展开，则在释放后继续传播首个 panic。普通 Drop 不会阻塞或隐式运行异步回调，必须显式等待完成才能保证释放。
外部 Arc 仍遵循 Rust 所有权；transient 由调用者管理。集成测试使用现有
`yog-script-runtime`，但不引入生产依赖。

- **Transient：** 每次解析创建一个新实例。
- **Scoped：** 每个作用域一个实例。
- **Singleton：** 同一个容器的所有作用域共享一个实例。

重复注册、缺少依赖项、循环以及单例直接或间接捕获作用域服务均视为错误。
作用域销毁时，先释放使用方，再释放其依赖项。调用者保留的 `Arc`
仍遵循 Rust 正常的所有权规则，可以延长对象的生命周期。

此容器没有全局注册表，不改变 Yog ABI，不替代现有服务总线，也不在语言
之间传递 Rust/JVM 对象。

参见[使用示例](README.md)。

### 共享原生宿主 Scope

实验性 `--runtime` 生成器支持带 `in Scope scope` 参数、返回
`Shared<Clock>` 的方法直接调用 `scope.Resolve<Clock>()` 或
`scope.ResolveKeyed<Clock, Primary>()`。生成的 Rust 方法接收
`&yog_di::Scope`，返回 `yog_di::Arc<YsClock>`。Rust 宿主在已有
ContainerBuilder 中注册同一个生成类型；两个调用方共享同一个对象、
生命周期缓存和依赖图。返回标量的 readonly 实例方法或静态方法可以保存
不可变的局部 Shared，通过 Value 只读访问具体服务、调用 readonly 方法或
使用 in 借用。in Shared<T> 参数映射为 &Arc<T>，直接借用已解析服务，
无查找、克隆或引用计数更新。重复访问同一个句柄不会重复解析服务。当前只支持具体生成类、
值记录和受支持的标量的直接同步解析。私有 readonly Shared<T> 字段可通过
构造函数注入，使用 move 一次转移拥有的参数。生成的 Rust 构造函数保存类型化
工厂输入的原始 Arc<T>，只读成员直接借用，不需要 Scope、额外解析或克隆。
带 in Scope 参数且返回标量的原生 YS 方法也可以调用此类构造函数，
例如 `new Reader(move clock)`，其中 clock 是 Resolve 或 ResolveKeyed
获得的不可变局部句柄。该转移不复制、不重复解析，也不为 Reader 单独分配堆内存。
隐式复制、移动借用句柄及移动后访问均会被拒绝。
任意别名、通用原生 YS 注册、异步解析及 JVM 与 Rust
之间的对象共享尚未实现；
JVM 仍使用独立的现有容器。

### 原生异步作用域租约

实验性 `--runtime` 后端支持拥有型 Shared<Scope>：
`public static async Task<Shared<Clock>> ResolveClock(Shared<Scope> scope)
=> await scope.Value.ResolveAsync<Clock>();`。生成 Rust 接收
Arc<yog_di::Scope>，返回 yog_script_runtime::Task<YsClock>；
Task 的观察结果已是 Arc，因此无需额外的 Arc 包装。
ResolveKeyedAsync 复用同一类型化键、依赖图和生命周期缓存。
挂起使用已进入的共享调度器；完成、失败或调度器取消后释放作用域租约，
不会使已返回的服务句柄失效。显式 dispose_async 仍要求独占所有权。
丢弃观察者不取消激活。当前仅支持直接 await 的静态适配器
以及已支持的具体 Shared<T> 结果；通用原生异步 DI 注册及 JVM/Rust 跨运行时对象共享尚未实现。

同步缓存解析在原有槽锁内直接克隆类型化服务句柄，不再增减中间类型擦除
所有者的引用计数。异步解析同步图时亦然；激活、生命周期身份和释放行为不变。

已激活的异步单例及作用域槽也直接克隆类型化 Arc，包括 trait 对象和键控服务。
类型擦除包装器留在槽内，类型不匹配不会重新激活；发布、等待和释放规则不变。
本地 Rust 1.100 x86-64 Release 测试，每轮 262144 次解析、九轮中位数：
单例 63.091/63.321 → 54.791/53.126 ns，键控作用域 62.921/63.985 → 54.345/52.174 ns。
这是公共 API 缓存解析成本，不是激活、调度或整个应用吞吐量。
复现：`cargo test -p yog-di --release --test async_cached_bench -- --ignored --nocapture`。
