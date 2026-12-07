// SPDX-License-Identifier: Apache-2.0
export { a } from "./a";
export * from "./b";
import { c } from "./c";
const o = {
  m() { return c(); },
  get g() { return 1; },
};
class A { m() { return this.m(); } }
class B { m() { return o.m(); } }
const { x, y: z } = pair();
const [p, q] = arr();
