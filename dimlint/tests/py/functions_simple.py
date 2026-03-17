# fmt: off

### simple functions + args/kwargs + positional-only and keyword-only

def add(a, b):
    return a + b

x = add(2, 3)              #! x == int[5]
_ = add(1, 1)              #! _ == int[2]

def inc(a, /, step=1):
    return a + step

y = inc(5)                 #! y == int[6]
z = inc(5, 2)              #! z == int[7]

# mix positional-only, defaults, keyword-only

def mix(a, b=10, /, c=3, *, d, e=1):
    return a + b + c + d + e

m1 = mix(1, 2, 3, d=4)      #! m1 == int[11]
m2 = mix(1, c=5, d=6)       #! m2 == int[23]
m3 = mix(1, 2, c=3, d=4, e=5) #! m3 == int[15]

# keyword argument ordering and defaults

def ksum(a, /, b=2, *, c=3, d=4):
    return a + b + c + d

k1 = ksum(1, d=10, c=5)     #! k1 == int[18]
k2 = ksum(1, b=6, c=7, d=8) #! k2 == int[22]
