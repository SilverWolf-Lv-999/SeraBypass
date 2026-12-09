package io.github.seraphina.utility.jvm.fixture;

class ReferenceParent {
    protected Object inheritedReference;

    ReferenceParent(Object reference) {
        inheritedReference = reference;
    }
}
