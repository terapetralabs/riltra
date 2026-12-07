// SPDX-License-Identifier: Apache-2.0
mod m { pub fn nested() { helper(); } }
pub trait T { fn sig(&self); fn defaulted(&self) { helper(); } }
pub struct S;
impl T for S {
    fn sig(&self) { helper(); }
}
impl S { fn inherent(&self) { helper(); } }
extern "C" { fn ext(x: i32) -> i32; }
fn helper() {}
fn generic<X>(v: X) -> X { v }
fn main() { S.inherent(); generic::<i32>(1); }
