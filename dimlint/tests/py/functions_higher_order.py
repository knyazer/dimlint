# fmt: off

### lambdas

double = lambda x: x * 2
d5 = double(5)
#! d5 == int[10]
d0 = double(0)
#! d0 == int[0]

add = lambda a, b: a + b
s = add(3, 7)
#! s == int[10]

### functions returning functions

def make_adder(n):
    def adder(x):
        return x + n
    return adder

add5 = make_adder(5)
r1 = add5(10)
#! r1 == int[15]
r2 = add5(0)
#! r2 == int[5]

### conditional function selection

def inc(x):
    return x + 1

def dec(x):
    return x - 1

flag = 3
if flag > 0:
    op = inc
else:
    op = dec
v1 = op(10)
#! v1 == int[11]

### functions as arguments

def apply(f, x):
    return f(x)

v2 = apply(inc, 5)
#! v2 == int[6]
v3 = apply(dec, 5)
#! v3 == int[4]
v4 = apply(lambda x: x * x, 4)
#! v4 == int[16]

### uncertain function selection (both branches taken)

y = int("x")
if y > 0:
    chosen = inc
else:
    chosen = dec
v5 = chosen(10)
#! v5 == 9 | 11

### lambda in conditional expression

pick = inc if flag > 0 else dec
v6 = pick(100)
#! v6 == int[101]
