def target(x):
    return x + 1

def _helper(x):
    return target(x)

def run():
    return _helper(1)
