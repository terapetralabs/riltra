// SPDX-License-Identifier: Apache-2.0
package edge;
import static java.util.Collections.emptyList;
class Edge {
    Edge() { this(1); }
    Edge(int n) {}
    @Deprecated
    void old() { emptyList(); new Edge(); }
    enum E { X; E() {} void m() {} }
    record R(int x) { R {} }
    interface I { default void d() { old(); } }
}
