package io.github.seraphina.stack;

public record PrintedStackFrame(StackTraceElement element) implements StackWalker.StackFrame {
    @Override
    public String getClassName() {
        return element.getClassName();
    }

    @Override
    public String getMethodName() {
        return element.getMethodName();
    }

    @Override
    public Class<?> getDeclaringClass() {
        throw new UnsupportedOperationException("A printed stack frame has no declaring Class");
    }

    @Override
    public int getByteCodeIndex() {
        return -1;
    }

    @Override
    public String getFileName() {
        return element.getFileName();
    }

    @Override
    public int getLineNumber() {
        return element.getLineNumber();
    }

    @Override
    public boolean isNativeMethod() {
        return element.isNativeMethod();
    }

    @Override
    public StackTraceElement toStackTraceElement() {
        return element;
    }

    @Override
    public String toString() {
        return element.toString();
    }
}
