# fmt: off
### containers and list comprehensions

a = [str(x) for x in range(10000)]
b = [int(x) for x in range(100000)]
c = a + b
#! c == top

p = [str(x) for x in range(10)]
#! p == top

p += [int(x) for x in range(100000)]
#! p == top

q = ("a", "b")
#! q == top
