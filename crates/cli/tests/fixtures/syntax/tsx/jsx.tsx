// SPDX-License-Identifier: Apache-2.0
import { helper } from "./helper";
interface Props { n: number }
export function App({ n }: Props) {
  return <Widget value={helper(n)} title="x" />;
}
const withType = <T,>(x: T): T => x;
class Box {
  render() { return <App n={1} />; }
}
const el = <span onClick={() => helper(2)} />;
helper(0);
