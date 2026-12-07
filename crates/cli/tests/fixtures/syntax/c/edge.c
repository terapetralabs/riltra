// SPDX-License-Identifier: Apache-2.0
#include "a.h"
int __attribute__((used)) attr_fn(void) { return 0; }
static int *ret_ptr(void) { return 0; }
int (*ret_fp(void))(int) { return 0; }
typedef int (*cb)(int);
typedef int A, B;
int use(void) { return ret_ptr() != 0; }
