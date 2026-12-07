// SPDX-License-Identifier: Apache-2.0
import { helper } from "./helper";
export function over(x: string): void;
export function over(x: number): void;
export function over(x: any): void { helper(); }
namespace N { export function inner() { helper(); } }
type Id<T> = T;
const id = <T>(x: T): T => x;
abstract class AC {}
