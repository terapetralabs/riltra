# SPDX-License-Identifier: Apache-2.0
import os as operating
from pkg import thing as alias
@decorator
async def outer():
    def inner():
        return alias()
    return await inner()
def shadow():
    outer()
    def outer():
        pass
    return outer()
