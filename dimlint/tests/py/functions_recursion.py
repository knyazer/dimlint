# fmt: off

### recursion (direct + mutual)

def fact(n, /):
    if n <= 1:
        return 1
    return n * fact(n - 1)

f5 = fact(5)                  #! f5 == int[120]
f1 = fact(1)                  #! f1 == int[1]


def fib(n, /):
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

fb6 = fib(6)                  #! fb6 == int[8]
fb7 = fib(7)                  #! fb7 == int[13]

# mutual recursion

def is_even(n, /):
    if n == 0:
        return 1
    return is_odd(n - 1)

def is_odd(n, /):
    if n == 0:
        return 0
    return is_even(n - 1)

e1 = is_even(6)               #! e1 == int[1]
O1 = is_odd(7)                 #! O1 == int[1]

# recursion with keyword-only default

def countdown(n, /, *, step=1):
    if n <= 0:
        return 0
    return 1 + countdown(n - step, step=step)

cd = countdown(5, step=2)      #! cd == int[3]
