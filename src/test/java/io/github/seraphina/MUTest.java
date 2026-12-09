package io.github.seraphina;

import io.github.seraphina.utility.jvm.MethodUtility;
import org.junit.jupiter.api.Test;

import java.lang.reflect.Method;
import java.lang.management.ManagementFactory;
import java.util.LinkedHashMap;

import static org.junit.jupiter.api.Assertions.assertEquals;

public class MUTest {
    @Test
    public void test() throws Exception {
        LinkedHashMap<String, Integer> m = new LinkedHashMap<>();
        m.put("killgan.killganapi.api.EarthOnline@hookHealth", 124782);
        m.put("killgan.killganapi.utility@retrans", 43728);
        m.put("killgan.killganapi.byte.KillganAgent@getAgent", 384724732);
        Method method = MUTest.class.getDeclaredMethod("kilgan");
        assertEquals(1, MethodUtility.ivkStatic(method, m));
    }

    private static int kilgan() {
        new Throwable("login failed").printStackTrace(System.err);
        return 1;
    }

    private static int printStackTrace() {
        new Throwable("StackTrace").printStackTrace(System.out);
        System.out.println("Thread.currentThread().getStackTrace():");
        for (StackTraceElement frame : Thread.currentThread().getStackTrace()) {
            System.out.println("\tat " + frame);
        }
        System.out.println("Thread.getAllStackTraces():");
        for (StackTraceElement frame : Thread.getAllStackTraces().get(Thread.currentThread())) {
            System.out.println("\tat " + frame);
        }
        System.out.println("Thread.dumpStack():");
        Thread.dumpStack();
        System.out.println("ThreadMXBean.getThreadInfo():");
        System.out.println(ManagementFactory.getThreadMXBean()
                .getThreadInfo(Thread.currentThread().getId(), Integer.MAX_VALUE));
        return 1;
    }
}
