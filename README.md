个人练手项目，仅作为学习用途。
只能在Windows上运行，因为我没有MacOS，Liunx以后看情况
该项目基于JDK17科研，其余版本不保证

低技术力，勿喷

该项目写的小东西都是未经生产环境验证的，仅能用于测试环境

rust层代码由AI编写，实现思路由我提供。

`MethodUtility.ivkStatic` / `ivkObj` 接受 `Map<String, Integer>` 指定用于展示的完整堆栈：键为 `类名@方法名`，值为行号。帧顺序遵循 Map 的迭代顺序，需要固定顺序时使用 `LinkedHashMap`；空 Map 表示不展示栈帧。

```java
Map<String, Integer> stack = new LinkedHashMap<>();
stack.put("java.lang.System@println", 1);
stack.put("seraphina.Null@null", 12);
Object result = MethodUtility.ivkStatic(Start.class.getMethod("a"), stack);
```

对应展示帧为 `java.lang.System.println(System.java:1)` 和 `seraphina.Null.null(Null.java:12)`。调用不会自动打印，目标方法的返回值直接返回；`void` 返回 `null`。普通 `Method` 入口调用无参方法，有参方法使用 `LambdaManager.getMethod` 预先绑定参数。`ivkObj` 对 `LambdaMethod` 使用传入实例重新绑定，保留参数，不改变原 Lambda。

首次调用自动安装 ASM Agent，运行环境须有 JDK 17 的 Attach API 且允许 Attach。安装只重转换 `Throwable`、`Thread`、`StackWalker`、`ThreadInfo` 四个类，不扫描所有已加载类。展示替换在当前调用线程内生效，支持嵌套调用和并发隔离，退出时恢复前一作用域；不会向子线程或线程池任务传播。

覆盖异常的 `printStackTrace` 三种入口、`getStackTrace`、cause/suppressed、`Thread.getStackTrace`、`Thread.getAllStackTraces`、`Thread.dumpStack`，以及不带 `RETAIN_CLASS_REFERENCE` 的 `StackWalker.walk/forEach`。作用域内构建的普通异常及直接返回或抛出的异常会保留展示帧，允许调用后再打印。查看其他线程时仅替换处于调用作用域中的线程。

其他线程通过 `targetThread.getStackTrace()`、`Thread.getAllStackTraces()`、`ThreadMXBean.getThreadInfo()` 或 `ThreadMXBean.dumpAllThreads()` 采样时，也按被采样线程的作用域替换。`ThreadInfo` 在构建快照时替换，`getStackTrace()`、`toString()` 及基于该快照的 JMX 数据使用相同结果；调用前已取得的快照保持原样，调用内取得的快照在调用退出后保留替换内容。管理接口的替换长度不超过原采样长度，因此仍遵循 `maxDepth` 限制。锁对象信息保留，但锁所在的原始栈帧与替换栈不存在对应关系，其 `lockedStackDepth` 设为 `-1`、`lockedStackFrame` 设为 `null`。

`MUTest` 直接打印异常栈、当前线程栈、全线程采样中的当前线程栈、`Thread.dumpStack()` 和 `ThreadInfo`。`Thread.dumpStack()` 按 JDK 默认行为输出到标准错误，其余示例输出到标准输出。

这会替换 Java API 提供的展示数据，不修改 JVM 实际执行栈。`StackWalker.getCallerClass` 和带 `RETAIN_CLASS_REFERENCE` 的遍历保留真实类信息，以兼容 Log4j 等调用方识别逻辑。JVMTI、`jstack`、`jcmd Thread.print`、原生崩溃日志、自定义堆栈采集或已格式化文本不在此覆盖范围。Map 中的名称甚至可以不存在，无法据此构造可执行的真实栈帧；执行栈还依赖方法元数据、字节码位置、返回地址、局部变量和 GC 映射。
