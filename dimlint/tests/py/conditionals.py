# fmt: off

### simple conditionals

x = 5
if x == 5:
    y = 3
else:
    j = 3
#! x == int[5]; y == int[3]; j == UNBOUND

if x < 4:
    y = 9
else:
    y = 7
    x = 2
#! y == int[7]; x == int[2]

### multiple conditions one after another
z = 8
p = True
cnt = 0
if p:
    z = 5
    cnt += 1
    if z > z - 1:
        p = False
    cnt += 1
    if p:
        cnt += 1
    if z < 4 and cnt > 0:
        cnt += 1
else:
    cnt += 1
#! cnt == int[2]; p == False

### uncertain conditionals
y = int("x")
x = 0
if y > 5:
    x = 2
else:
    x = 3
#! x == int[2, 3]

x = "a" if y > 5 else 0
#! x == top
