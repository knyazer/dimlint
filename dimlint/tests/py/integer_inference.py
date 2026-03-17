# fmt: off

### basic ops
x = 5          #! x == int[5]
y = x + 2      #! y == int[7]; x == int[5]
z = y * x + 5  #! z == int[40]

x = 11         #! x == int[11]; y == int[7]; z == int[40]
y = x + 2 - 3  #! y == int[10]; x == int[11]; z == int[40]

y //= 2        #! y == int[5]
z //= 2        #! z == int[20]

n = ((5 + 3) // 3 + 7 - 2) * 7 #! n == int[49]

### some (basic) list stuff to allow for loops
i = range(5)   #! i == top

### loops

c = 0
for x in range(5):
    c += x
#! c == int[10]

c2 = 0
for y in i:
    c2 += y
#! c2 == top

for m in range(20):
    ...
#! m == int[19]

for t in range(20):
    j = t
    k = t - 1
#! j == int[19]; k == int[18]

### multi-loops
sum = 0
for i in range(5):
    for j in range(i):
        sum += i + j
#! sum == int[40]
