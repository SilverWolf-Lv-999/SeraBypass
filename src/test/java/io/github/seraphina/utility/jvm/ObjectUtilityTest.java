package io.github.seraphina.utility.jvm;

import io.github.seraphina.utility.jvm.fixture.ObjectRemovalProbe;
import org.junit.jupiter.api.Test;

import java.io.File;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

class ObjectUtilityTest {
    @Test
    void acceptsNull() {
        assertDoesNotThrow(() -> ObjectUtility.removed(null));
    }

    @Test
    void reportsMissingSymbolsWithoutChangingReferences() {
        assumeTrue(System.getProperty("os.name").startsWith("Windows")
                && Runtime.version().feature() == 17
                && !Files.isRegularFile(Path.of(System.getProperty("java.home"), "bin/server/jvm.pdb")));
        Object target = new Object();
        Object[] references = {target};
        UnsupportedOperationException failure = assertThrows(UnsupportedOperationException.class,
                () -> ObjectUtility.removed(target));
        assertTrue(failure.getMessage().contains("HotSpot"));
        assertSame(target, references[0]);
    }

    @Test
    void clearsHeapStacksAndJniHandlesInChildVms() throws Exception {
        Path javaHome = Path.of(System.getProperty("java.home"));
        assumeTrue(System.getProperty("os.name").startsWith("Windows")
                && Runtime.version().feature() == 17
                && Files.isRegularFile(javaHome.resolve("bin/server/jvm.pdb")));
        Path directory = Path.of("build/object-removal-test").toAbsolutePath();
        Files.createDirectories(directory);
        Path library = directory.resolve("native/release/object_reference_probe.dll");
        Path compileLog = directory.resolve("native-compile.log");
        Process compiler = new ProcessBuilder("cargo", "build", "--release",
                "--manifest-path", "src/test/natives/Cargo.toml", "--target-dir", directory.resolve("native").toString())
                .redirectErrorStream(true).redirectOutput(compileLog.toFile()).start();
        boolean compiled = compiler.waitFor(60, TimeUnit.SECONDS);
        if (!compiled) {
            compiler.destroyForcibly().waitFor();
        }
        assertTrue(compiled, "Native fixture compilation timed out");
        assertEquals(0, compiler.exitValue(), Files.readString(compileLog));
        var classpath = new LinkedHashSet<String>();
        for (ClassLoader loader = ObjectRemovalProbe.class.getClassLoader(); loader != null;
             loader = loader.getParent()) {
            if (loader instanceof URLClassLoader urlLoader) {
                for (URL url : urlLoader.getURLs()) {
                    classpath.add(Path.of(url.toURI()).toString());
                }
            }
        }
        classpath.addAll(List.of(System.getProperty("java.class.path").split(File.pathSeparator)));
        List<List<String>> modes = List.of(
                List.of("-Xint", "-XX:+UseG1GC"),
                List.of("-Xbatch", "-XX:+UseG1GC"),
                List.of("-Xbatch", "-XX:+UseSerialGC", "-XX:-UseCompressedOops"),
                List.of("-Xbatch", "-XX:+UseParallelGC"),
                List.of("-XX:+UseZGC"),
                List.of("-XX:+UseShenandoahGC"));
        for (int index = 0; index < modes.size(); index++) {
            Path log = directory.resolve("probe-" + index + ".log");
            var command = new ArrayList<String>();
            command.add(javaHome.resolve("bin/java.exe").toString());
            command.addAll(modes.get(index));
            command.addAll(List.of("-Xmx256m", "-XX:ErrorFile=" + directory.resolve("hs_err_pid%p.log"),
                    "-cp", String.join(File.pathSeparator, classpath),
                    ObjectRemovalProbe.class.getName(), index < 4 ? library.toString() : "unsupported"));
            Process child = new ProcessBuilder(command).redirectErrorStream(true)
                    .redirectOutput(log.toFile()).start();
            boolean finished = child.waitFor(60, TimeUnit.SECONDS);
            if (!finished) {
                child.destroyForcibly().waitFor();
            }
            String output = Files.readString(log);
            assertTrue(finished, modes.get(index) + " timed out: " + output);
            assertEquals(0, child.exitValue(), modes.get(index) + ": " + output);
            assertTrue(output.contains(index < 4 ? "OBJECT_REMOVAL_OK" : "UNSUPPORTED_GC_OK"), output);
        }
    }
}
