// SPDX-License-Identifier: Apache-2.0
package edge
import (
	"fmt"
	. "os"
	_ "embed"
)
type (
	A int
	B struct{ N int }
	C interface{ M() }
)
func (b *B) Method() { fmt.Println(); Exit(0) }
func Fn() { b := &B{}; b.Method() }
