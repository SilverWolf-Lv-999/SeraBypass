package io.github.seraphina.utility.jvm.fixture;

class ReferenceHolder extends ReferenceParent {
    volatile Object reference;
    final Object finalReference;
    final Object other;

    ReferenceHolder(Object reference, Object other) {
        super(reference);
        this.reference = reference;
        this.finalReference = reference;
        this.other = other;
    }
}
