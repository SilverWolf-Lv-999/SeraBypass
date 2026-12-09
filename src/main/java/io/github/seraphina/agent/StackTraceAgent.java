package io.github.seraphina.agent;

import com.sun.tools.attach.VirtualMachine;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.FieldInsnNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.InsnNode;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.lang.management.ThreadInfo;
import java.security.ProtectionDomain;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.jar.JarFile;

public final class StackTraceAgent implements ClassFileTransformer {
    private final Set<String> transformedClasses = new HashSet<>();

    public static void main(String[] arguments) throws Exception {
        VirtualMachine machine = VirtualMachine.attach(arguments[0]);
        try {
            machine.loadAgent(arguments[1], arguments[2]);
        } finally {
            machine.detach();
        }
    }

    public static void agentmain(String bootstrapJar, Instrumentation instrumentation) throws Exception {
        instrumentation.appendToBootstrapClassLoaderSearch(new JarFile(bootstrapJar));
        Class<?> context = Class.forName("io.github.seraphina.stack.StackTraceContext", true, null);
        Class.forName("io.github.seraphina.stack.PrintedStackFrame", true, null);
        instrumentation.redefineModule(Object.class.getModule(), Set.of(context.getModule()),
                Map.of(), Map.of(), Set.of(), Map.of());
        instrumentation.redefineModule(ThreadInfo.class.getModule(), Set.of(context.getModule()),
                Map.of(), Map.of(), Set.of(), Map.of());
        Class<?>[] targets = {Throwable.class, Thread.class, StackWalker.class, ThreadInfo.class};
        StackTraceAgent transformer = new StackTraceAgent();
        instrumentation.addTransformer(transformer, true);
        try {
            instrumentation.retransformClasses(targets);
            if (transformer.transformedClasses.size() != targets.length) {
                throw new IllegalStateException("Could not transform all stack trace entry points");
            }
            context.getField("installed").setBoolean(null, true);
        } catch (Throwable failure) {
            instrumentation.removeTransformer(transformer);
            instrumentation.retransformClasses(targets);
            throw failure;
        }
    }

    @Override
    public byte[] transform(ClassLoader loader, String className, Class<?> classBeingRedefined,
                            ProtectionDomain protectionDomain, byte[] classfileBuffer) {
        if (!Set.of("java/lang/Throwable", "java/lang/Thread", "java/lang/StackWalker",
                "java/lang/management/ThreadInfo").contains(className)) {
            return null;
        }
        String context = "io/github/seraphina/stack/StackTraceContext";
        ClassNode node = new ClassNode();
        new ClassReader(classfileBuffer).accept(node, 0);
        int changes = 0;
        for (MethodNode method : node.methods) {
            for (AbstractInsnNode instruction : method.instructions.toArray()) {
                InsnList replacement = new InsnList();
                if (className.equals("java/lang/Throwable") && instruction.getOpcode() == Opcodes.ARETURN) {
                    if (method.name.equals("fillInStackTrace") && method.desc.equals("()Ljava/lang/Throwable;")) {
                        replacement.add(new VarInsnNode(Opcodes.ALOAD, 0));
                        replacement.add(new InsnNode(Opcodes.DUP));
                        replacement.add(new FieldInsnNode(Opcodes.GETFIELD, className, "stackTrace",
                                "[Ljava/lang/StackTraceElement;"));
                        replacement.add(new MethodInsnNode(Opcodes.INVOKESTATIC, context, "capture",
                                "([Ljava/lang/StackTraceElement;)[Ljava/lang/StackTraceElement;", false));
                        replacement.add(new FieldInsnNode(Opcodes.PUTFIELD, className, "stackTrace",
                                "[Ljava/lang/StackTraceElement;"));
                    } else if (method.name.equals("getOurStackTrace")) {
                        replacement.add(new MethodInsnNode(Opcodes.INVOKESTATIC, context, "capture",
                                "([Ljava/lang/StackTraceElement;)[Ljava/lang/StackTraceElement;", false));
                    }
                } else if (className.equals("java/lang/Thread") && instruction.getOpcode() == Opcodes.ARETURN) {
                    if (method.name.equals("getStackTrace")) {
                        replacement.add(new VarInsnNode(Opcodes.ALOAD, 0));
                        replacement.add(new MethodInsnNode(Opcodes.INVOKESTATIC, context, "threadStack",
                                "([Ljava/lang/StackTraceElement;Ljava/lang/Thread;)[Ljava/lang/StackTraceElement;", false));
                    } else if (method.name.equals("getAllStackTraces")) {
                        replacement.add(new MethodInsnNode(Opcodes.INVOKESTATIC, context, "allStacks",
                                "(Ljava/util/Map;)Ljava/util/Map;", false));
                    }
                } else if (className.equals("java/lang/management/ThreadInfo")
                        && method.name.equals("initialize") && instruction.getOpcode() == Opcodes.RETURN) {
                    for (String field : new String[]{"stackTrace", "lockedMonitors"}) {
                        String descriptor = field.equals("stackTrace")
                                ? "[Ljava/lang/StackTraceElement;" : "[Ljava/lang/management/MonitorInfo;";
                        replacement.add(new VarInsnNode(Opcodes.ALOAD, 0));
                        replacement.add(new InsnNode(Opcodes.DUP));
                        replacement.add(new FieldInsnNode(Opcodes.GETFIELD, className, field, descriptor));
                        replacement.add(new VarInsnNode(Opcodes.ALOAD, 1));
                        replacement.add(new MethodInsnNode(Opcodes.INVOKESTATIC, context,
                                field.equals("stackTrace") ? "managementStack" : "managementMonitors",
                                "(" + descriptor + "Ljava/lang/Thread;)" + descriptor, false));
                        replacement.add(new FieldInsnNode(Opcodes.PUTFIELD, className, field, descriptor));
                    }
                } else if (className.equals("java/lang/StackWalker")
                        && instruction instanceof MethodInsnNode call
                        && call.owner.equals("java/lang/StackStreamFactory")
                        && call.name.equals("makeStackTraverser")) {
                    replacement.add(new VarInsnNode(Opcodes.ALOAD, 0));
                    replacement.add(new FieldInsnNode(Opcodes.GETFIELD, className, "retainClassRef", "Z"));
                    replacement.add(new MethodInsnNode(Opcodes.INVOKESTATIC, context, "wrap",
                            "(Ljava/util/function/Function;Z)Ljava/util/function/Function;", false));
                }
                if (replacement.size() != 0) {
                    method.instructions.insertBefore(instruction, replacement);
                    changes++;
                }
            }
        }
        if (changes == 0) {
            throw new IllegalStateException("No stack trace entry point found in " + className);
        }
        ClassWriter writer = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        node.accept(writer);
        transformedClasses.add(className);
        return writer.toByteArray();
    }
}
