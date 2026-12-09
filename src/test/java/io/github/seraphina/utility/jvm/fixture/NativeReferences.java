package io.github.seraphina.utility.jvm.fixture;

import java.util.concurrent.CountDownLatch;

class NativeReferences {
    static native long create(Object target, boolean weak);
    static native boolean clearedAndRelease(long handle, boolean weak);
    static native boolean holdLocal(Object target, CountDownLatch ready, CountDownLatch release);
    static native boolean holdAttached(Object target, CountDownLatch ready, CountDownLatch release);
}
