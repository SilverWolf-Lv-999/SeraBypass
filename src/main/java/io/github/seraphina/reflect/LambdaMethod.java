package io.github.seraphina.reflect;

import java.util.Objects;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;

public class LambdaMethod<T> extends SeraLambda<T> {
    @FunctionalInterface
    public interface ReturnInvoker {
        Object invoke() throws Throwable;
    }

    @FunctionalInterface
    public interface VoidInvoker {
        void invoke() throws Throwable;
    }

    private final ReturnInvoker returnInvoker;
    private final VoidInvoker voidInvoker;
    private final Method targetMethod;
    private final Object receiver;
    private final Object[] arguments;

    LambdaMethod(Object invoker, Method targetMethod, Object receiver, Object[] arguments) {
        Objects.requireNonNull(invoker, "invoker");
        this.returnInvoker = targetMethod.getReturnType() == void.class ? null : (ReturnInvoker) invoker;
        this.voidInvoker = targetMethod.getReturnType() == void.class ? (VoidInvoker) invoker : null;
        this.targetMethod = targetMethod;
        this.receiver = receiver;
        this.arguments = arguments.clone();
    }

    @SuppressWarnings("unchecked")
    public LambdaMethod<T> bind(Object instance) {
        if (Modifier.isStatic(targetMethod.getModifiers())) {
            if (instance != null) {
                throw new IllegalArgumentException("A static lambda does not accept a receiver");
            }
        } else if (!targetMethod.getDeclaringClass().isInstance(instance)) {
            throw new IllegalArgumentException("An instance of " + targetMethod.getDeclaringClass().getName()
                    + " is required for " + targetMethod);
        }
        return instance == receiver ? this
                : (LambdaMethod<T>) LambdaManager.createMethod(targetMethod, instance, arguments);
    }

    @Override
    @SuppressWarnings("unchecked")
    public T get() {
        try {
            if (voidInvoker != null) {
                voidInvoker.invoke();
                return null;
            }
            return (T) returnInvoker.invoke();
        } catch (Throwable throwable) {
            throw LambdaManager.rethrow(throwable);
        }
    }

    @Override
    public void ivk() {
        try {
            if (voidInvoker != null) {
                voidInvoker.invoke();
            } else {
                returnInvoker.invoke();
            }
        } catch (Throwable throwable) {
            throw LambdaManager.rethrow(throwable);
        }
    }
}
