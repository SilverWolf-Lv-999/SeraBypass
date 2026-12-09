package io.github.seraphina.utility.jvm;

import io.github.seraphina.agent.StackTraceAgent;
import io.github.seraphina.reflect.LambdaMethod;
import io.github.seraphina.utility.UnsafeUtility;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.tree.ClassNode;

import java.io.InputStream;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodType;
import java.lang.invoke.VarHandle;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.TimeUnit;
import java.util.jar.Attributes;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;
import java.util.jar.JarOutputStream;
import java.util.jar.Manifest;

public final class StackTraceUtility {
    private static volatile MethodHandle swapStack;

    public static Object invoke(LambdaMethod.ReturnInvoker target, Map<String, Integer> stack) {
        Objects.requireNonNull(target, "target");
        Objects.requireNonNull(stack, "stack");
        List<StackTraceElement> elements = new ArrayList<>(stack.size());
        for (Map.Entry<String, Integer> entry : stack.entrySet()) {
            String name = Objects.requireNonNull(entry.getKey(), "stack frame");
            int separator = name.indexOf('@');
            if (separator < 1 || separator != name.lastIndexOf('@') || separator == name.length() - 1) {
                throw new IllegalArgumentException("Expected class@method: " + name);
            }
            String className = name.substring(0, separator);
            String fileName = className.substring(className.lastIndexOf('.') + 1).split("\\$", 2)[0] + ".java";
            elements.add(new StackTraceElement(className, name.substring(separator + 1), fileName,
                    Objects.requireNonNull(entry.getValue(), "line number")));
        }
        StackTraceElement[] printedStack = elements.toArray(StackTraceElement[]::new);
        install();
        StackTraceElement[] previous;
        try {
            previous = (StackTraceElement[]) swapStack.invokeExact(printedStack);
        } catch (Throwable failure) {
            throw new IllegalStateException("Could not enter stack trace scope", failure);
        }
        try {
            Object result = target.invoke();
            if (result instanceof Throwable throwable) {
                replaceThrowable(throwable, printedStack);
            }
            return result;
        } catch (Throwable throwable) {
            replaceThrowable(throwable, printedStack);
            UnsafeUtility.UNSAFE.throwException(throwable);
            return null;
        } finally {
            try {
                StackTraceElement[] ignored = (StackTraceElement[]) swapStack.invokeExact(previous);
            } catch (Throwable failure) {
                throw new IllegalStateException("Could not restore stack trace scope", failure);
            }
        }
    }

    private static void replaceThrowable(Throwable throwable, StackTraceElement[] stack) {
        VarHandle stackTrace;
        try {
            stackTrace = UnsafeUtility.TRUSTED_LOOKUP.findVarHandle(
                    Throwable.class, "stackTrace", StackTraceElement[].class);
        } catch (ReflectiveOperationException exception) {
            throw new IllegalStateException("Could not access the throwable display stack", exception);
        }
        Set<Throwable> visited = Collections.newSetFromMap(new IdentityHashMap<>());
        ArrayDeque<Throwable> pending = new ArrayDeque<>();
        pending.add(throwable);
        while (!pending.isEmpty()) {
            Throwable current = pending.removeFirst();
            if (!visited.add(current)) {
                continue;
            }
            synchronized (current) {
                stackTrace.set(current, stack.clone());
            }
            if (current.getCause() != null) {
                pending.addLast(current.getCause());
            }
            Collections.addAll(pending, current.getSuppressed());
        }
    }

    private static synchronized void install() {
        if (swapStack != null) {
            return;
        }
        try {
            Class<?> context;
            try {
                context = Class.forName("io.github.seraphina.stack.StackTraceContext", true, null);
            } catch (ClassNotFoundException ignored) {
                context = null;
            }
            if (context == null || !(boolean) UnsafeUtility.TRUSTED_LOOKUP.findStaticGetter(
                    context, "installed", boolean.class).invokeExact()) {
                Path directory = Files.createTempDirectory("sera-stack-trace-");
                directory.toFile().deleteOnExit();
                Path bootstrap = directory.resolve("bootstrap.jar");
                Path agent = directory.resolve("agent.jar");
                Path log = directory.resolve("attach.log");
                bootstrap.toFile().deleteOnExit();
                agent.toFile().deleteOnExit();
                log.toFile().deleteOnExit();
                try (JarOutputStream output = new JarOutputStream(Files.newOutputStream(bootstrap))) {
                    for (String name : List.of("StackTraceContext", "PrintedStackFrame")) {
                        String resource = "io/github/seraphina/stack/" + name + ".class";
                        output.putNextEntry(new JarEntry(resource));
                        try (InputStream input = StackTraceUtility.class.getClassLoader().getResourceAsStream(resource)) {
                            Objects.requireNonNull(input, resource).transferTo(output);
                        }
                        output.closeEntry();
                    }
                }
                Manifest manifest = new Manifest();
                manifest.getMainAttributes().put(Attributes.Name.MANIFEST_VERSION, "1.0");
                manifest.getMainAttributes().putValue("Agent-Class", StackTraceAgent.class.getName());
                manifest.getMainAttributes().putValue("Can-Retransform-Classes", "true");
                try (JarOutputStream output = new JarOutputStream(Files.newOutputStream(agent), manifest)) {
                    String resource = StackTraceAgent.class.getName().replace('.', '/') + ".class";
                    output.putNextEntry(new JarEntry(resource));
                    try (InputStream input = StackTraceAgent.class.getClassLoader().getResourceAsStream(resource)) {
                        Objects.requireNonNull(input, resource).transferTo(output);
                    }
                    output.closeEntry();
                    Set<String> entries = new HashSet<>();
                    for (Class<?> dependency : List.of(ClassReader.class, ClassNode.class)) {
                        Path dependencyPath = Path.of(dependency.getProtectionDomain().getCodeSource().getLocation().toURI());
                        try (JarFile dependencyJar = new JarFile(dependencyPath.toFile())) {
                            var resources = dependencyJar.entries();
                            while (resources.hasMoreElements()) {
                                JarEntry entry = resources.nextElement();
                                if (!entry.getName().startsWith("org/objectweb/asm/")
                                        || !entry.getName().endsWith(".class") || !entries.add(entry.getName())) {
                                    continue;
                                }
                                output.putNextEntry(new JarEntry(entry.getName()));
                                try (InputStream input = dependencyJar.getInputStream(entry)) {
                                    input.transferTo(output);
                                }
                                output.closeEntry();
                            }
                        }
                    }
                }
                Path java = Path.of(System.getProperty("java.home"), "bin",
                        System.getProperty("os.name").startsWith("Windows") ? "java.exe" : "java");
                Process process = new ProcessBuilder(java.toString(), "--add-modules=jdk.attach", "-cp",
                        agent.toString(), StackTraceAgent.class.getName(), Long.toString(ProcessHandle.current().pid()),
                        agent.toString(), bootstrap.toString())
                        .redirectErrorStream(true).redirectOutput(log.toFile()).start();
                try {
                    if (!process.waitFor(30, TimeUnit.SECONDS)) {
                        process.destroyForcibly();
                        throw new IllegalStateException("Timed out attaching the stack trace agent");
                    }
                } catch (InterruptedException exception) {
                    process.destroyForcibly();
                    Thread.currentThread().interrupt();
                    throw new IllegalStateException("Interrupted while attaching the stack trace agent", exception);
                }
                if (process.exitValue() != 0) {
                    throw new IllegalStateException("Could not attach the stack trace agent: " + Files.readString(log));
                }
                context = Class.forName("io.github.seraphina.stack.StackTraceContext", true, null);
                if (!(boolean) UnsafeUtility.TRUSTED_LOOKUP.findStaticGetter(
                        context, "installed", boolean.class).invokeExact()) {
                    throw new IllegalStateException("The stack trace agent did not finish installation");
                }
            }
            swapStack = UnsafeUtility.TRUSTED_LOOKUP.findStatic(context, "swap",
                    MethodType.methodType(StackTraceElement[].class, StackTraceElement[].class));
        } catch (Throwable failure) {
            throw new IllegalStateException("Could not install stack trace display hooks", failure);
        }
    }
}
