package io.github.seraphina;

import io.github.seraphina.utility.jvm.MethodUtility;
import org.junit.jupiter.api.Test;

import java.lang.reflect.Method;
import java.util.LinkedHashMap;

import static org.junit.jupiter.api.Assertions.assertEquals;

public class MUTest {
    @Test
    public void test() throws Exception {
        LinkedHashMap<String, Integer> m = new LinkedHashMap<>();
        m.put("java.lang.System@println", 1);
        m.put("seraphina.Null@null", 12);
        Method method = MUTest.class.getDeclaredMethod("printStackTrace");
        assertEquals(1, MethodUtility.ivkStatic(method, m));
    }

    private static int printStackTrace() {
        new Throwable("StackTrace").printStackTrace(System.out);
        return 1;
    }
}
