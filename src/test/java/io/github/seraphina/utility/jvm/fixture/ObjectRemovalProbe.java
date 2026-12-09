package io.github.seraphina.utility.jvm.fixture;

import io.github.seraphina.utility.jvm.ObjectUtility;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.management.ManagementFactory;
import java.lang.ref.SoftReference;
import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;

public class ObjectRemovalProbe {
    private static Object staticReference;
    private static volatile boolean release;
    private static volatile boolean ready;
    private static volatile boolean cleared;

    public static void main(String[] arguments) throws Throwable {
        ObjectUtility.removed(null);
        if (arguments.length != 0 && arguments[0].equals("unsupported")) {
            Object value = new Object();
            Object[] references = {value};
            try {
                ObjectUtility.removed(value);
                throw new AssertionError("Unsupported collector was accepted");
            } catch (UnsupportedOperationException expected) {
                require(expected.getMessage().contains("G1, Parallel or Serial"), "Unexpected failure: " + expected);
                require(value == references[0], "Unsupported collector modified a reference");
            }
            System.out.println("UNSUPPORTED_GC_OK");
            return;
        }
        Object target = new String("target");
        Object other = new String("target");
        Object[] array = {target, other, target};
        var list = new ArrayList<Object>();
        list.add(target);
        list.add(other);
        var weak = new WeakReference<>(target);
        var soft = new SoftReference<>(target);
        var holder = new ReferenceHolder(target, other);
        staticReference = target;
        for (int index = 0; index < 50000; index++) {
            hold(other, false);
        }
        Object captured = target;
        Thread thread = new Thread(() -> cleared = hold(captured, true));
        thread.start();
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10);
        while (!ready && System.nanoTime() < deadline) {
            Thread.onSpinWait();
        }
        require(ready, "Java stack holder did not start");
        long global = 0;
        long weakGlobal = 0;
        AtomicBoolean nativeCleared = new AtomicBoolean();
        AtomicBoolean attachedCleared = new AtomicBoolean();
        CountDownLatch nativeReady = new CountDownLatch(2);
        CountDownLatch nativeRelease = new CountDownLatch(1);
        Thread nativeThread = null;
        Thread attachedThread = null;
        if (arguments.length != 0) {
            System.load(arguments[0]);
            global = NativeReferences.create(target, false);
            weakGlobal = NativeReferences.create(target, true);
            nativeThread = new Thread(() -> nativeCleared.set(
                    NativeReferences.holdLocal(captured, nativeReady, nativeRelease)));
            nativeThread.start();
            attachedThread = new Thread(() -> attachedCleared.set(
                    NativeReferences.holdAttached(captured, nativeReady, nativeRelease)));
            attachedThread.start();
            require(nativeReady.await(10, TimeUnit.SECONDS), "JNI local holder did not start");
        }
        try {
            ObjectUtility.removed(target);
        } finally {
            release = true;
            nativeRelease.countDown();
        }
        thread.join(10000);
        require(!thread.isAlive() && cleared, "Java stack reference survived");
        require(target == null, "Calling stack reference survived");
        require(captured == null, "Captured stack reference survived");
        require(staticReference == null, "Static reference survived");
        require(array[0] == null && array[1] == other && array[2] == null, "Array references mismatch");
        require(list.get(0) == null && list.get(1) == other, "List references mismatch");
        require(holder.reference == null && holder.finalReference == null && holder.inheritedReference == null && holder.other == other,
                "Instance references mismatch");
        require(weak.get() == null && soft.get() == null, "Reference referent survived");
        if (nativeThread != null) {
            nativeThread.join(10000);
            require(!nativeThread.isAlive() && nativeCleared.get(), "JNI local reference survived");
            attachedThread.join(10000);
            require(!attachedThread.isAlive() && attachedCleared.get(), "Attached JNI/JVMTI reference survived");
            require(NativeReferences.clearedAndRelease(global, false), "JNI global reference survived");
            require(NativeReferences.clearedAndRelease(weakGlobal, true), "JNI weak global reference survived");
        }
        for (int index = 0; index < 3; index++) {
            System.gc();
            byte[] allocation = new byte[1024 * 1024];
            require(allocation.length == 1024 * 1024, "Allocation failed after removal");
        }
        require(other.equals("target"), "Equal unrelated object changed");
        ClassWriter writer = new ClassWriter(0);
        writer.visit(Opcodes.V17, Opcodes.ACC_PUBLIC,
                "io/github/seraphina/utility/jvm/fixture/OperandStackTarget", null, "java/lang/Object", null);
        var method = writer.visitMethod(Opcodes.ACC_PUBLIC | Opcodes.ACC_STATIC,
                "erase", "(Ljava/lang/Object;)Ljava/lang/Object;", null, null);
        method.visitCode();
        method.visitVarInsn(Opcodes.ALOAD, 0);
        method.visitInsn(Opcodes.DUP);
        method.visitMethodInsn(Opcodes.INVOKESTATIC, "io/github/seraphina/utility/jvm/ObjectUtility",
                "removed", "(Ljava/lang/Object;)V", false);
        method.visitInsn(Opcodes.ARETURN);
        method.visitMaxs(2, 1);
        method.visitEnd();
        writer.visitEnd();
        var lookup = MethodHandles.lookup().defineHiddenClass(writer.toByteArray(), true);
        var erase = lookup.findStatic(lookup.lookupClass(), "erase", MethodType.methodType(Object.class, Object.class));
        for (int index = 0; index < 3; index++) {
            Object arrayTarget = new Object[]{other};
            Object[] references = {arrayTarget, other};
            Object result = erase.invokeExact(arrayTarget);
            require(result == null, "Operand stack reference survived");
            require(arrayTarget == null && references[0] == null && references[1] == other,
                    "Repeated array removal failed");
            System.gc();
        }
        Object largeTarget = new byte[32 * 1024 * 1024];
        var memory = ManagementFactory.getMemoryMXBean();
        long usedBefore = memory.getHeapMemoryUsage().getUsed();
        long collectionsBefore = ManagementFactory.getGarbageCollectorMXBeans().stream()
                .mapToLong(bean -> Math.max(0, bean.getCollectionCount())).sum();
        ObjectUtility.removed(largeTarget);
        long collectionsAfter = ManagementFactory.getGarbageCollectorMXBeans().stream()
                .mapToLong(bean -> Math.max(0, bean.getCollectionCount())).sum();
        long reclaimed = usedBefore - memory.getHeapMemoryUsage().getUsed();
        require(largeTarget == null, "Large target reference survived");
        require(collectionsAfter >= collectionsBefore + 2, "Follow-up GC did not complete");
        require(reclaimed >= 16 * 1024 * 1024, "Large target memory was not reclaimed: " + reclaimed);
        System.out.println("RECLAIMED_HEAP_BYTES=" + reclaimed);
        System.out.println("OBJECT_REMOVAL_OK");
    }

    private static boolean hold(Object value, boolean wait) {
        if (wait) {
            ready = true;
            while (!release) {
                Thread.onSpinWait();
            }
        }
        return value == null;
    }

    private static void require(boolean condition, String message) {
        if (!condition) {
            throw new AssertionError(message);
        }
    }
}
