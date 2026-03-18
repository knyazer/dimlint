## Design principles
1. One false positive is worse than 100 false negatives. But better than a thousand :)
2. Be opinionated. If a certain detectable design decision will likely lead to a bug, warn about it.
3. Be configurable. Ruff-style.

## Jaxpr compiler in rust?

Jaxprs - intermediate representations of jax - are something that any jax program goes through at some point of its life.
However, one would have to deal with quite a bit of syntax-wrestling to construct a compiler from python into jaxprs statically,
since jaxpr were explicitly made to be built from interpreting python code. Besides, some of the checks couldn't be done on jaxpr level, we will
have to deal with the heavy meta-programming machinery of python, and I don't want to do this.

## Symbolic interpreter

A script like
```py
def fn(x: Float[Array, "size1"], y: Float[Array, "size2"]):
  return jnp.sum(x) + y
```
can be trivially done symbolically, meaning we have 'size1' and 'size2' as "symbols" - variables.
And, we feel like this is the way to catch most of the jax issues.
One could even see that you can catch _all_ of the runtime errors - since one is forced to have constant shapes,
shapes of the intermediate arrays/output arrays are *guaranteed* to be the results of pure functions of the input shapes and constants.

The most complex case one would have to handle is something like
```py
@jit
def fn(x: Float[Array, "s1"]):
  array_shape = read_config_file().array_shape # ran during trace-time, ignored at lowering stage
  return x.reshape((array_shape, x.shape[0] // array_shape))
```
which is, of course, a totally unhinged function; but one can simply see that the part that actually gets executed on the device
still keeps the constant shapes, it's just that we have a kind of closure around array_shape. So the following function is equivavelent,
while having the fn being pure:
```py
def impure_fn(x: Float[Array, "s1"]):
  array_shape = read_config_file().array_shape
  @jit
  def pure_fn(x: Float[Array, "s1"], array_shape: static):
    return x.reshape((array_shape, x.shape[0] // array_shape))
  return pure_fn(x, array_shape)
```
this is still bad: the output shapes do depend on inputs, but they depend on _static_ inputs. We can't really use symbolic reasoning here.
Imagine array_shape being 0 - then x.reshape will fail. So we do need to track values of variables, sadly; or we have to track the constraints,
at least.

## Constraints

Here we are effectively simulating astroid, though with a significantly different implementation.

We implement a kind of approximate interpreter (possibly compiler in the future) - that "executes" everything we can, with placeholders
for access outside of the runtime. Variable values are largely defined by constraints instead of the actual values.

```py
x = 5
y = 3
z = int(input())

# env: {x: int[==5], y: int[==3], z: int[]}

if x < z:
  # env: {x: int[==5], y: int[==3], z: int[>5]}
```

Tracking shapes of arrays becomes funny, because each dimension is an integer, and so the shape constrains are more like constraints on tuples.
We do have to make a choice however, since we cannot afford to hold all the possible values for arrays in memory. We have to become approximate.
We choose the "standard" representations to be the shape + any-value constraint, as follows:
```py
x = np.array([1,2,3])
if input() == 'good luck':
  x = np.array([[1,2,3], [4,5,6]])

# env: {x: oneOf[np.u32[3,; >=1, <=3], np.u32[2,3; >=1, <=6]]}
```

In some cases this is obviously bad, and we should try to be more precise. So we keep a reference to the last access of a variable, and
a few intermediate environments. For example, if one sets up this very complex array, then does some maths, and checks that e.g. arr[0] has
a particular value, we _can_ figure it out, it's just that we don't want to waste compute preemptively. So we can unroll to the previous 
state of the environment, the last one we cached, and then try to recompute it.

But for now, we stick with one-pass solver.


Now, a good question about our representation ability: Let's say we have
```py
if input() == 'y':
  x = 5
else:
  x = 2
```

but we have capacity for only one additional constraint, so we can't do x: oneOf[==5, ==2], it must be an actual upper-lower bound constraint.
Here we resort to marking the constraint as "vacuous", and just saying that x: <=5, >=2.

Vacuous means that we won't throw if there exists at least one configuration for which environment could be reoslved without errors.

Non-vacuous implies that we should be able to resolve for all possible combinations. For instance:

```py
if unknown():
  x = 1
else:
  x = 2

if unknown():
  y = 3
else:
  y = 4

f(x, y)
```

should we try to resolve f(x, y) for all the possible combinations, and throw if it fails - or should we find at least one
configuration in which it doesn't fail, and if we manage we don't fail?

like, do we fail if f: lambda x, y: assert False -> fail!
on f: lambda x, y: assert x == 0 -> fail!

but on f: lambda x, y: assert x == 2 -> ???


this is a perfect example when we need to not throw uselessly: since we don't know what's happening in unknown,
we should be reluctant to make any assumptions

in a similar case,
```py
if unknown():
  x = 5
else:
  x = 1

f(x)
```
and forcing one constraint, we _won't_ fail f: lambda x: assert x == 2, since while technically it is resolvable to "fail",
in practice we don't have the capacity to infer that.

While you might want to separate these two kinds of uncertainty - unknowable unkowns (we literally have no idea),
and knowable unknown (errors of the model), we feel like there is little value here. Let's say we have a tool that lets the person know
which annotation will be most beneficial - e.g. marking a particular value as "int" or something. Then we really should just judge that
based off the total "utility" we gain from this annotation, independently from whether this is our system not being able to handle a particular
construct, or it is an actual under-constrained unknown value (e.g. file read)

---

Okay, now I think we are done with basics. We construct the environments (path dependent!), where environments in the most generic
sense are small black boxes, that accept the following interface:

```py
Env
# eval computes a simply pure function based off parameter names, returns an environment after the function is executed
# the function can be impure - e.g. modifying the global state is allowed
eval: self:Env, lambda fn, result_name:str, param_1_name:str, param_2_name:str, ... -> Env
# merge two environments
add: self:Env, env:Env -> new_env
# returns true iff the environment is consistent
consistent: self: Env -> bool
```
Checking whether a particular variable lies in a good range of values should be done via sub, cuz the alternative of calling
`eval(lambda x: x == 5, _result, var_of_interest)._result` requires a "getter" for the values from the environment, which is an implementation detail.

I guess. Idk if this astraction makes sense: it's very set-centric, the merge methods can be thought of as literally adding two sets together,
where eval is the way to add/remove values from the set.

And the `consistent` methods returns if the environment could be resolved. You can also make a wrapper around it saying like "does x == 5? merge(env, {assert x == 5})"

The point of this abstraction is that we want to allow definitions that are not explicit, e.g. something like "x < y", where y is
a variable that depends on things that are not yet defined. Then we can resolve stuff like "x > y & x < y + 2" if using `sub` method,
but there is not really anything you could return with `get` method that will answer right away if it is resolvable.

Right.

So one can think about this whole approach as more of an approximate interpreter, rather than
a typechecker: we try to interpret the python program, while reducing loops/ignoring unknowns.


Talking about the abstract version of things:

the lattice we are concerned about is as follows:

standard values:

floats: intervals with a possible inclusion of boundary point, also nan, +inf, -inf are all special guys
integers: intervals with inclusion of zero and one as special important points
bools: true or false, not much there; could be either ofc
strings: just the interval on the length, special case is no length
enums: one bool per element, e.g. could it be XYZ?


containers:

tuples: int interval size + per-size lattice per each value, up to size 8 - when we instead start using the same sub-lattice for all values
lists: same as tuples
dicts: handled the same as a tuple of key/value pairs, as soon as we get to length 8 we start tracking all keys/all values as sub-lattices, the same for all the values

- important: to avoid very large tuples, like tuple(tuple(tuple(...))), we constrain the whole thing to be like 
