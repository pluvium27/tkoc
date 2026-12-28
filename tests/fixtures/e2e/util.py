#!/usr/bin/env python3
from math import gcd


def lcm(a: int, b: int) -> int:
    return a // gcd(a, b) * b


print([lcm(4, 6), lcm(7, 13)])
