package io.github.seraphina.utility.jvm;

import io.github.seraphina.reflect.LambdaManager;
import org.junit.jupiter.api.Test;

import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.*;

class MethodUtilityTest {
    private static final Map<String, Integer> STACK = new LinkedHashMap<>();

    static {
        STACK.put("java.lang.System@println", 1);
        STACK.put("seraphina.Null@null", 12);
    }

    @Test
    void rewritesCaughtAndDeferredExceptions() throws Exception {
        Object[] result = (Object[]) MethodUtility.ivkStatic(
                Targets.class.getDeclaredMethod("printInside"), STACK);
        for (int index = 0; index < 2; index++) {
            String text = (String) result[index];
            assertTrue(text.contains("java.lang.System.println(System.java:1)"), text);
            assertTrue(text.contains("seraphina.Null.null(Null.java:12)"), text);
            assertTrue(text.contains("Caused by:"), text);
            assertTrue(text.contains("Suppressed:"), text);
            assertFalse(text.contains("Targets.printInside"), text);
        }
        StringWriter deferred = new StringWriter();
        ((Throwable) result[2]).printStackTrace(new PrintWriter(deferred));
        assertTrue(deferred.toString().contains("seraphina.Null.null(Null.java:12)"));
        assertFalse(deferred.toString().contains("Targets.printInside"));
        assertNotEquals("java.lang.System", new Throwable().getStackTrace()[0].getClassName());
    }

    @Test
    void coversThreadAndWalkerDisplays() throws Exception {
        Object[] traces = (Object[]) MethodUtility.ivkStatic(
                Targets.class.getDeclaredMethod("traces"), STACK);
        for (Object trace : traces) {
            assertEquals(List.of("java.lang.System.println(System.java:1)",
                    "seraphina.Null.null(Null.java:12)"), trace);
        }
    }

    @Test
    void preservesClassReferenceWalkers() throws Exception {
        assertEquals(Targets.class, MethodUtility.ivkStatic(
                Targets.class.getDeclaredMethod("declaringClass"), STACK));
    }

    @Test
    void bindsInstanceLambdasWithoutChangingTheOriginal() throws Exception {
        Targets first = new Targets(10);
        Targets second = new Targets(30);
        var lambda = LambdaManager.<Integer>getMethod(Targets.class, "add", first, 4);
        assertEquals(34, MethodUtility.ivkObj(lambda, second, STACK));
        assertEquals(14, lambda.get());
        assertEquals(30, MethodUtility.ivkObj(Targets.class.getDeclaredMethod("value"), second, STACK));
        assertEquals("bound", MethodUtility.ivkStatic(
                LambdaManager.getMethod(Targets.class, "echo", null, "bound"), STACK));
    }

    @Test
    void propagatesOriginalThrowableAndRewritesOldCauses() {
        IllegalStateException original = new IllegalStateException("outer", new Exception("old cause"));
        original.addSuppressed(new Exception("old suppressed"));
        original.getCause().addSuppressed(original);
        Throwable caught = assertThrows(IllegalStateException.class, () -> MethodUtility.ivkStatic(
                LambdaManager.getMethod(Targets.class, "fail", null, original), STACK));
        assertSame(original, caught);
        for (Throwable throwable : List.of(caught, caught.getCause(), caught.getSuppressed()[0])) {
            assertEquals(2, throwable.getStackTrace().length);
            assertEquals("java.lang.System", throwable.getStackTrace()[0].getClassName());
        }
        assertNotEquals("java.lang.System", new Throwable().getStackTrace()[0].getClassName());
    }

    @Test
    void retainsDisplayForNonWritableThrowables() {
        RuntimeException original = new RuntimeException("non-writable", null, false, false) {
            @Override
            public void setStackTrace(StackTraceElement[] stackTrace) {
                throw new AssertionError("The display must not invoke an override");
            }
        };
        Throwable caught = assertThrows(RuntimeException.class, () -> MethodUtility.ivkStatic(
                LambdaManager.getMethod(Targets.class, "fail", null, original), STACK));
        assertSame(original, caught);
        assertEquals("java.lang.System", caught.getStackTrace()[0].getClassName());
    }

    @Test
    void restoresScopeAfterAnInnerFailure() throws Exception {
        StackTraceElement[] trace = (StackTraceElement[]) MethodUtility.ivkStatic(
                Targets.class.getDeclaredMethod("nestedFailure"), STACK);
        assertEquals("java.lang.System", trace[0].getClassName());
        assertNotEquals("java.lang.System", new Throwable().getStackTrace()[0].getClassName());
    }

    @Test
    void restoresOuterScopeAfterNestedCalls() throws Exception {
        Object[] results = (Object[]) MethodUtility.ivkStatic(
                Targets.class.getDeclaredMethod("nested"), STACK);
        assertEquals("nested.Scope", ((StackTraceElement[]) results[0])[0].getClassName());
        assertEquals("java.lang.System", ((StackTraceElement[]) results[1])[0].getClassName());
        assertNotEquals("java.lang.System", new Throwable().getStackTrace()[0].getClassName());
    }

    @Test
    void scopesAreIndependentAcrossThreads() throws Exception {
        var executor = Executors.newFixedThreadPool(2);
        CountDownLatch started = new CountDownLatch(2);
        CountDownLatch release = new CountDownLatch(1);
        try {
            var first = executor.submit(() -> MethodUtility.ivkStatic(
                    LambdaManager.getMethod(Targets.class, "awaitTrace", null, started, release),
                    Map.of("first.Thread@run", 3)));
            var second = executor.submit(() -> MethodUtility.ivkStatic(
                    LambdaManager.getMethod(Targets.class, "awaitTrace", null, started, release),
                    Map.of("second.Thread@run", 4)));
            assertTrue(started.await(10, TimeUnit.SECONDS));
            var active = Thread.getAllStackTraces().values().stream()
                    .flatMap(Arrays::stream).map(StackTraceElement::getClassName).toList();
            assertTrue(active.contains("first.Thread"));
            assertTrue(active.contains("second.Thread"));
            assertNotEquals("first.Thread", new Throwable().getStackTrace()[0].getClassName());
            release.countDown();
            assertEquals("first.Thread", ((StackTraceElement[]) first.get(10, TimeUnit.SECONDS))[0].getClassName());
            assertEquals("second.Thread", ((StackTraceElement[]) second.get(10, TimeUnit.SECONDS))[0].getClassName());
        } finally {
            release.countDown();
            executor.shutdownNow();
        }
    }

    @Test
    void validatesInvocationsAndSupportsEmptyStacks() throws Exception {
        assertEquals(0, ((StackTraceElement[]) MethodUtility.ivkStatic(
                Targets.class.getDeclaredMethod("trace"), Map.of())).length);
        assertThrows(IllegalArgumentException.class, () -> MethodUtility.ivkStatic(
                Targets.class.getDeclaredMethod("trace"), Map.of("bad frame", 1)));
        assertThrows(IllegalArgumentException.class, () -> MethodUtility.ivkStatic(
                Targets.class.getDeclaredMethod("value"), STACK));
        assertThrows(IllegalArgumentException.class, () -> MethodUtility.ivkObj(
                Targets.class.getDeclaredMethod("trace"), new Targets(0), STACK));
        assertThrows(IllegalArgumentException.class, () -> MethodUtility.ivkStatic(
                LambdaManager.getMethod(Targets.class, "value", new Targets(0)), STACK));
    }

    private static final class Targets {
        private final int value;

        private Targets(int value) {
            this.value = value;
        }

        private int value() {
            return value;
        }

        private int add(int amount) {
            return value + amount;
        }

        private static String echo(String value) {
            return value;
        }

        private static void fail(Throwable throwable) throws Throwable {
            throw throwable;
        }

        private static Object[] printInside() {
            Exception exception = new Exception("outer", new Exception("cause"));
            exception.addSuppressed(new Exception("suppressed"));
            StringWriter writer = new StringWriter();
            exception.printStackTrace(new PrintWriter(writer));
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            exception.printStackTrace(new PrintStream(bytes, true, StandardCharsets.UTF_8));
            return new Object[]{writer.toString(), bytes.toString(StandardCharsets.UTF_8), exception};
        }

        private static Object[] traces() {
            var each = new java.util.ArrayList<String>();
            StackWalker.getInstance().forEach(frame -> each.add(frame.toString()));
            return new Object[]{
                    Arrays.stream(Thread.currentThread().getStackTrace()).map(Object::toString).toList(),
                    Arrays.stream(Thread.getAllStackTraces().get(Thread.currentThread())).map(Object::toString).toList(),
                    StackWalker.getInstance().walk(frames -> frames.map(Object::toString).toList()),
                    each};
        }

        private static Class<?> declaringClass() {
            return StackWalker.getInstance(StackWalker.Option.RETAIN_CLASS_REFERENCE)
                    .walk(frames -> frames.findFirst().orElseThrow().getDeclaringClass());
        }

        private static StackTraceElement[] trace() {
            return new Throwable().getStackTrace();
        }

        private static Object[] nested() throws Exception {
            Object inner = MethodUtility.ivkStatic(Targets.class.getDeclaredMethod("trace"),
                    Map.of("nested.Scope@run", 7));
            return new Object[]{inner, new Throwable().getStackTrace()};
        }

        private static StackTraceElement[] nestedFailure() {
            try {
                MethodUtility.ivkStatic(LambdaManager.getMethod(Targets.class, "fail", null,
                        new IllegalStateException("inner")), Map.of("nested.Scope@run", 7));
            } catch (IllegalStateException ignored) {
                return new Throwable().getStackTrace();
            }
            throw new AssertionError("The inner invocation must fail");
        }

        private static StackTraceElement[] awaitTrace(CountDownLatch started, CountDownLatch release)
                throws InterruptedException {
            started.countDown();
            if (!release.await(10, TimeUnit.SECONDS)) {
                throw new IllegalStateException("Trace test timed out");
            }
            return trace();
        }
    }
}
