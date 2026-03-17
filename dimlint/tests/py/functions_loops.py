# fmt: off

### functions with loops, early returns, and control flow

def sum_to(n, /):
    total = 0
    for i in range(n + 1):
        total += i
    return total

s1 = sum_to(5)               #! s1 == int[15]
s2 = sum_to(0)               #! s2 == int[0]


def find_first_even(limit, /, *, min_value=0):
    for i in range(limit):
        if i % 2 == 0 and i >= min_value:
            return i
    return -1

f1 = find_first_even(10, min_value=5)  #! f1 == int[6]
f2 = find_first_even(3, min_value=1)   #! f2 == int[2]
f3 = find_first_even(1, min_value=2)   #! f3 == int[-1]

# underscore variable in loop

def add_with_offset(n, /, *, offset=0):
    total = 0
    for _ in range(n):
        total += 1
    return total + offset

aw = add_with_offset(3, offset=4)      #! aw == int[7]

# nested loops inside a function

def grid_sum(size, /):
    acc = 0
    for i in range(size):
        for j in range(i):
            acc += i + j
    return acc

gs = grid_sum(5)              #! gs == int[40]
