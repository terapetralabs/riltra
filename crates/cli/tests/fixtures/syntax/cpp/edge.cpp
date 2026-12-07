// SPDX-License-Identifier: Apache-2.0
#include "b.h"
namespace a::b { void ns_fn() {} }
template <typename T> struct Box { T v; };
template <typename T> void Box<T>::put(T x) {}
struct V { V() {} };
V::~V() {}
[[nodiscard]] int free_fn() { return 0; }
class C { public: C() { helper(); } };
void helper() {}
