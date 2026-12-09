package io.github.seraphina.utility.jvm;

import io.github.seraphina.jnct.api.JVM;

public final class ObjectUtility {
    public static void removed(Object object) {
        JVM.removeObject(object);
    }
}
