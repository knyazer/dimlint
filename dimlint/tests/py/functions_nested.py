# fmt: off

### nested functions + closures + nonlocal + multi-level scope

def outer(a):
    b = a + 1
    def inner(c, /, *, d=0):
        return a + b + c + d
    return inner

f = outer(2)
n1 = f(3, d=4)              #! n1 == int[12]
n2 = f(1)                    #! n2 == int[6]

# shadowing between levels

def outer_shadow(x):
    y = 5
    def inner(y):
        return x + y
    return inner

f2 = outer_shadow(10)
s1 = f2(7)                   #! s1 == int[17]

# nonlocal mutation

def counter(start):
    x = start
    def inc():
        nonlocal x
        x = x + 1
        return x
    return inc

c = counter(5)
a = c()                      #! a == int[6]
b = c()                      #! b == int[7]

# deeper nesting with captures

def level1(p):
    q = p + 1
    def level2(r):
        s = q + r
        def level3(t=0):
            return p + q + r + s + t
        return level3
    return level2

f3 = level1(2)
f4 = f3(3)
res = f4(4)                  #! res == int[16]
