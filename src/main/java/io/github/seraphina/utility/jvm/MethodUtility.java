package io.github.seraphina.utility.jvm;

import io.github.seraphina.reflect.LambdaMethod;
import io.github.seraphina.utility.UnsafeUtility;

import java.lang.invoke.MethodHandle;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.Map;
import java.util.Objects;

public final class MethodUtility {
    public static Object ivkStatic(Method method, Map<String, Integer> stack) {
        Objects.requireNonNull(method, "method");
        if (!Modifier.isStatic(method.getModifiers())) {
            throw new IllegalArgumentException("A static method is required: " + method);
        }
        return invoke(method, null, stack);
    }

    public static Object ivkStatic(LambdaMethod<?> method, Map<String, Integer> stack) {
        return StackTraceUtility.invoke(method.bind(null)::get, stack);
    }

    public static Object ivkObj(Method method, Object object, Map<String, Integer> stack) {
        Objects.requireNonNull(method, "method");
        if (Modifier.isStatic(method.getModifiers())) {
            throw new IllegalArgumentException("An instance method is required: " + method);
        }
        if (!method.getDeclaringClass().isInstance(Objects.requireNonNull(object, "object"))) {
            throw new IllegalArgumentException("Incompatible receiver for " + method);
        }
        return invoke(method, object, stack);
    }

    public static Object ivkObj(LambdaMethod<?> method, Object object, Map<String, Integer> stack) {
        return StackTraceUtility.invoke(method.bind(Objects.requireNonNull(object, "object"))::get, stack);
    }

    private static Object invoke(Method method, Object object, Map<String, Integer> stack) {
        if (method.getParameterCount() != 0) {
            throw new IllegalArgumentException("Use a bound LambdaMethod for method arguments: " + method);
        }
        try {
            MethodHandle handle = UnsafeUtility.TRUSTED_LOOKUP.unreflect(method).asFixedArity();
            MethodHandle target = object == null ? handle : handle.bindTo(object);
            return StackTraceUtility.invoke(target::invokeWithArguments, stack);
        } catch (IllegalAccessException exception) {
            throw new IllegalStateException("Could not access " + method, exception);
        }
    }
}
