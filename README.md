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

首次调用自动安装 ASM Agent，运行环境须有 JDK 17 的 Attach API 且允许 Attach。安装只重转换 `Throwable`、`Thread`、`StackWalker` 三个类，不扫描所有已加载类。展示替换在当前调用线程内生效，支持嵌套调用和并发隔离，退出时恢复前一作用域；不会向子线程或线程池任务传播。

覆盖异常的 `printStackTrace` 三种入口、`getStackTrace`、cause/suppressed、`Thread.getStackTrace`、`Thread.getAllStackTraces`、`Thread.dumpStack`，以及不带 `RETAIN_CLASS_REFERENCE` 的 `StackWalker.walk/forEach`。作用域内构建的普通异常及直接返回或抛出的异常会保留展示帧，允许调用后再打印。查看其他线程时仅替换处于调用作用域中的线程。

这会替换 Java API 提供的展示数据，不修改 JVM 实际执行栈。`StackWalker.getCallerClass` 和带 `RETAIN_CLASS_REFERENCE` 的遍历保留真实类信息，以兼容 Log4j 等调用方识别逻辑。JVMTI、管理接口线程转储、原生崩溃日志、自定义堆栈采集或已格式化文本不在此覆盖范围。
