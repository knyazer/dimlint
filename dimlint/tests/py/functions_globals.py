# fmt: off

### globals: read-only, read-write, global keyword, shadowing

g = 10
h = 3


def read_g():
    return g

def read_mix(x):
    return g + x + h

r1 = read_g()              #! r1 == int[10]
r2 = read_mix(5)           #! r2 == int[18]

# local shadowing of global name

def shadow(g):
    return g + 1

s1 = shadow(7)             #! s1 == int[8]
s2 = read_g()              #! s2 == int[10]

# local variable shadows global without global keyword

def local_shadow():
    g = 100
    return g + h

ls = local_shadow()        #! ls == int[103]
s3 = read_g()              #! s3 == int[10]

# write to global with global keyword

def bump():
    global g
    g = g + 5
    return g

b1 = bump()                #! b1 == int[15]
b2 = bump()                #! b2 == int[20]

# rebind global from parameter

def set_global(x, /):
    global g
    g = x
    return g

sg = set_global(42)         #! sg == int[42]
s4 = read_g()               #! s4 == int[42]

# global + local name collision with underscore
_ = 0
_ = read_g()                #! _ == int[42]
