package io.github.seraphina.stack;

import java.lang.management.MonitorInfo;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Function;
import java.util.stream.Stream;

public final class StackTraceContext {
    private static final Map<Thread, StackTraceElement[]> ACTIVE_STACKS = new ConcurrentHashMap<>();
    public static volatile boolean installed;

    public static StackTraceElement[] swap(StackTraceElement[] stack) {
        return stack == null ? ACTIVE_STACKS.remove(Thread.currentThread())
                : ACTIVE_STACKS.put(Thread.currentThread(), stack);
    }

    public static StackTraceElement[] capture(StackTraceElement[] original) {
        return threadStack(original, Thread.currentThread());
    }

    public static StackTraceElement[] threadStack(StackTraceElement[] original, Thread thread) {
        StackTraceElement[] stack = ACTIVE_STACKS.get(thread);
        return stack == null ? original : stack.clone();
    }

    public static StackTraceElement[] managementStack(StackTraceElement[] original, Thread thread) {
        StackTraceElement[] stack = ACTIVE_STACKS.get(thread);
        return stack == null ? original : Arrays.copyOf(stack, Math.min(stack.length, original.length));
    }

    public static MonitorInfo[] managementMonitors(MonitorInfo[] original, Thread thread) {
        if (!ACTIVE_STACKS.containsKey(thread)) {
            return original;
        }
        MonitorInfo[] monitors = new MonitorInfo[original.length];
        for (int index = 0; index < monitors.length; index++) {
            MonitorInfo monitor = original[index];
            monitors[index] = new MonitorInfo(monitor.getClassName(), monitor.getIdentityHashCode(), -1, null);
        }
        return monitors;
    }

    public static Map<Thread, StackTraceElement[]> allStacks(Map<Thread, StackTraceElement[]> original) {
        if (ACTIVE_STACKS.isEmpty()) {
            return original;
        }
        Map<Thread, StackTraceElement[]> result = new HashMap<>(original);
        result.replaceAll((thread, stack) -> threadStack(stack, thread));
        return result;
    }

    public static Function<Stream<StackWalker.StackFrame>, ?> wrap(
            Function<Stream<StackWalker.StackFrame>, ?> function, boolean retainClassReference) {
        if (retainClassReference) {
            return function;
        }
        StackTraceElement[] stack = ACTIVE_STACKS.get(Thread.currentThread());
        if (stack == null) {
            return function;
        }
        return original -> {
            try (Stream<StackWalker.StackFrame> frames = Arrays.stream(stack).map(PrintedStackFrame::new)) {
                return function.apply(frames);
            }
        };
    }
}
